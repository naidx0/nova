//! The person says who may, in a terminal. It is the door of their windows, which only they have, and so it says no more than
//! a window would. An engine without a window is answered for in this way.

use crate::{
    FORBIDDEN, NOBODY, WORDS,
    line::{HELLO, On, Stop},
    says::Says,
    words::Door as Does,
};
use nova_model::{Act, ActId, COMMANDS, Do, DoDoor, Down, NoCode, Outcome, PROTOCOL, Up, door::Door};
use std::{
    io::{self, IsTerminal},
    path::Path,
};
use tokio::time::timeout;

/// Set where nobody can type: a person who puts a computer up with a script of their own, and the tests.
const TYPED: &str = "NOVA_DOOR_BY_SCRIPT";

pub async fn does(folder: &Path, does: &Does, says: &mut Says) -> Result<(), Stop> {
    // Not one that an agent or a script runs by mistake. It is no wall: whoever runs as this person can do all that they can.
    let gives = matches!(does, Does::Open(true) | Does::Yes { .. } | Does::May { .. });
    if gives && !io::stdin().is_terminal() && std::env::var_os(TYPED).is_none() {
        return Err(Stop::new(FORBIDDEN, "Only you can allow this. Run it in a terminal."));
    }
    let nobody = || Stop::new(NOBODY, "Nova isn't running.");
    let mut on = On::to(folder).await.map_err(|_| nobody())?;
    on.says(&Up::Hello { protocol: PROTOCOL, window: COMMANDS[1].into() })?;
    on.says(&Up::Watch { since: None })?;
    let door = hears(&mut on, |down| if let Down::Door(it) = down { Some(it) } else { None }).await?;
    let Some(act) = act(does, &door)? else { return shows(says, &door) };
    let id = ActId::new();
    on.says(&Up::Do(Do { id, act: Act::Door(act) }))?;
    let mut last = door;
    let outcome = hears(&mut on, |down| match down {
        Down::Done { id: done, outcome } if done == id => Some(outcome),
        Down::Door(it) => {
            last = it;
            None
        }
        _ => None,
    })
    .await?;
    match outcome {
        Outcome::Ok => shows(says, &last),
        Outcome::No(no) if no.code == NoCode::Invalid => {
            Err(Stop::new(NOBODY, "This version of Nova can't do this. Update Nova."))
        }
        Outcome::No(no) => Err(no.into()),
    }
}

fn shows(says: &mut Says, door: &Door) -> Result<(), Stop> {
    says.door(door);
    Ok(())
}

async fn hears<T>(on: &mut On, mut is: impl FnMut(Down) -> Option<T>) -> Result<T, Stop> {
    let late = || Stop::new(NOBODY, "Nova isn't responding, or its version is too old. Update Nova.");
    let look = async {
        loop {
            // One that this program does not know is no answer to it.
            let words = on.ear.frame().await.map_err(|_| late())?;
            if let Some(it) = serde_json::from_slice(&words).ok().and_then(&mut is) {
                return Ok(it);
            }
        }
    };
    timeout(HELLO, look).await.map_err(|_| late())?
}

/// What was typed, for those that are there. Nothing: it only wants to see.
fn act(does: &Does, door: &Door) -> Result<Option<DoDoor>, Stop> {
    let asks = |code: &str| {
        let it = door.asks.iter().find(|it| it.code == code).map(|it| it.id);
        it.ok_or_else(|| Stop::new(WORDS, format!("No request with the code {code}.")))
    };
    let named = |name: &str| {
        let it = door.programs.iter().find(|it| it.name.to_lowercase() == name.to_lowercase()).map(|it| it.id);
        it.ok_or_else(|| Stop::new(WORDS, format!("No connected program is called {name:?}.")))
    };
    Ok(Some(match does {
        Does::Shows => return Ok(None),
        Does::Open(open) => DoDoor::Open(*open),
        Does::Yes { code, may } => DoDoor::Let { id: asks(code)?, may: *may },
        Does::No { code } => DoDoor::No { id: asks(code)? },
        Does::May { name, may } => DoDoor::May { id: named(name)?, may: *may },
        Does::End { name } => DoDoor::End { id: named(name)? },
    }))
}
