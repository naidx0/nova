//! Which pages of the web an agent read, for the list of its session. Of the words of a page goes on what they are known by
//! again, and nothing of the words themselves.

use nova_model::sources::{Print, Seen, Unread};
use serde_json::Value;

use crate::line::{Board, Line, No};
use crate::look::{evaluate, frames};
use crate::signs::is_door;

/// A page that asks for a password and says no more than this is only a door.
const FEW: usize = 600;

/// The page that stands there was read just now.
pub fn reads(line: &Line) {
    let Some(mut seen) = stands(&line.shared.board()) else { return };
    // Of an error nobody wants to know what else it says.
    if seen.status.and_then(Unread::of).or(seen.no).is_none() {
        let says = || evaluate(line, "", frames(line)?.first().ok_or("It is gone.")?.context, "nova.source()");
        match says() {
            Ok(it) => tells(&mut seen, &it),
            Err(No::Over) => return,
            // That it was read is so all the same.
            Err(No::Why(_)) => {}
        }
    }
    keeps(line, seen);
}

/// A step led somewhere, and it is written down when nothing is there. `to`: the address that never came.
pub fn did_not_come(line: &Line, to: Option<&str>) {
    let seen = match to.filter(|to| is_web(to)) {
        Some(to) => {
            let board = line.shared.board();
            let status = board.log.status(to);
            Some(Seen { address: board.clean(to), status, no: Some(Unread::NoAnswer), ..Seen::default() })
        }
        None => stands(&line.shared.board()).filter(|it| it.status.and_then(Unread::of).is_some()),
    };
    if let Some(seen) = seen {
        keeps(line, seen);
    }
}

/// The engine knows which of them are of this computer and none of a stranger.
fn is_web(address: &str) -> bool {
    ["http://", "https://"].iter().any(|it| address.starts_with(it))
}

/// What is known without a question to the page. Nothing: it has no server.
fn stands(board: &Board) -> Option<Seen> {
    is_web(&board.address).then(|| Seen {
        address: board.clean(&board.address),
        title: board.clean(&board.title),
        status: board.log.status(&board.address),
        no: board.trouble.as_ref().map(|_| Unread::NoAnswer),
        signed: board.paced,
        ..Seen::default()
    })
}

fn tells(seen: &mut Seen, says: &Value) {
    let word = |name: &str| says[name].as_str().unwrap_or_default();
    let text = word("text");
    let few = text.chars().filter(|c| c.is_alphanumeric()).take(FEW).count() < FEW;
    seen.no = if few && (says["password"] == true || says["asksIn"] == true && is_door(&seen.address)) {
        Some(Unread::SignIn)
    } else if says["costs"] == true {
        Some(Unread::Payment)
    } else {
        None
    };
    if seen.no.is_some() {
        return;
    }
    seen.dated = word("dated").chars().take(40).collect();
    seen.first = word("first").into();
    seen.print = Print::of(text);
}

/// Each document once for a program, however often it reads there.
fn keeps(line: &Line, seen: Seen) {
    line.record(|board| {
        let is = (board.document, seen.address.clone());
        match board.read.iter_mut().find(|it| it.0 == is) {
            Some(it) => it.1 = seen,
            None => board.read.push((is, seen)),
        }
    });
}
