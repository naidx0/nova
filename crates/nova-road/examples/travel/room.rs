//! Drive the owner from a second desk. The tab only knows the link it read and the six digits.
use super::{Engine, Trial, pause, reply, step, visit};
use crate::{Saved, Window};
use nova_desk::{Is, Strip};
use nova_link::Local;
use nova_model::{
    PersonId, ThingId, Who,
    rooms::{May, See, Share},
};
use nova_road::{Control, Device, Invitation};
use std::path::Path;

pub(super) struct Room {
    owner: Window,
    guest: PersonId,
    thread: ThingId,
}

pub(super) async fn offer(folder: &Path, control: &Control) -> Trial<(Room, Invitation)> {
    let local = Local::of(folder).map_err(|_| "local address")?;
    let mut owner = Window::new(local, Saved::new(), 71);
    owner.until(|w| w.here() && w.listed && w.agents).await.map_err(|_| "owner list")?;
    let thread = owner.desk.new_tab(Strip::Agent);
    owner.say(thread, "say Before the invitation").map_err(|_| "first turn")?;
    owner.until(|w| w.has(thread, "Before the invitation")).await.map_err(|_| "first reply")?;
    let guest = owner.desk.invite(thread, May::Read, See::FromNow);
    owner.until(|w| w.desk.room(thread).is_some()).await.map_err(|_| "room")?;
    owner.desk.call_me(thread, "Harbour");
    owner.until(|w| w.desk.room(thread).is_some_and(|r| r.owner.name == "Harbour")).await.map_err(|_| "name")?;
    let invite = control.invite_thread(ThingId(guest.0)).await.map_err(|_| "invite to room")?;
    Ok((Room { owner, guest, thread }, invite))
}

fn said(w: &Window, id: ThingId, guest: PersonId, words: &str) -> usize {
    (0..w.desk.rows(id))
        .filter_map(|i| w.desk.row(id, i))
        .filter(
            |row| matches!(&row.is, Is::Said(m) if m.text == words && matches!(m.by, Who::Person(p) if p.id == guest)),
        )
        .count()
}

impl Room {
    async fn copy(&mut self, folder: &Path) -> Trial<()> {
        let id = self.thread;
        let path = folder.join("Pier notes.txt");
        let text = "Meet at the pier\n\nBring two lamps, a blanket and a <map>.\nThe tide turns at 8.";
        std::fs::write(&path, text).map_err(|_| "write the original")?;
        self.owner.desk.put_in(id, Share::File { path: path.to_string_lossy().into_owned() });
        self.owner
            .until(|w| w.desk.room(id).is_some_and(|r| r.shared.len() == 1))
            .await
            .map_err(|_| "missing shared card")?;
        let room = self.owner.desk.room(id).ok_or("missing room")?;
        let item = room.shared[0].id;
        std::fs::write(&path, "This newer copy was never shared.").map_err(|_| "change the file")?;
        reply(b'f')?;
        if step().await? != b'e' {
            return Err("expected to end sharing");
        }
        self.owner.desk.unshare(id, item);
        self.owner
            .until(|w| w.desk.room(id).is_some_and(|r| r.shared.is_empty()))
            .await
            .map_err(|_| "the copy is still shared")?;
        eprintln!("Shared copy. File changed on disk, sharing ended by the owner.");
        reply(b'e')
    }

    async fn expect(&mut self, may: May) -> Trial<()> {
        let (thread, guest) = (self.thread, self.guest);
        self.owner
            .until(|w| {
                w.desk
                    .room(thread)
                    .is_some_and(|r| matches!(r.guests.as_slice(), [g] if g.who.id == guest && g.may == may))
            })
            .await
            .map_err(|_| "owner did not see the guest with the current grant")
    }

    pub(super) async fn walk(mut self, device: &Device, folder: &Path, engine: &mut Engine) -> Trial<()> {
        let log = folder.join("pretend.log");
        let first = step().await?;
        let narrow = match first {
            b'c' => return reply(b'c'),
            b'h' => false,
            b'n' => true,
            _ => return Err("expected a guest"),
        };
        self.expect(May::Read).await?;
        let (id, guest) = (self.thread, self.guest);
        self.owner.say(id, "A light on the pier").map_err(|_| "greeting")?;
        reply(first)?;
        for (command, may) in [(b'm', May::Write), (b'i', May::Read), (b'a', May::Ask)] {
            let mut next = step().await?;
            if may == May::Write && next == b'q' {
                self.owner
                    .until(|w| w.desk.room(id).is_some_and(|room| room.alone()))
                    .await
                    .map_err(|_| "the owner did not see the reader leave")?;
                reply(b'x')?;
                if step().await? != b'd' {
                    return Err("expected an empty phone");
                }
                let calls = std::fs::read_to_string(log).map_err(|_| "agent log")?;
                if !visit::calls(&calls).eq(["say say Before the invitation"]) {
                    return Err("a reader called the agent");
                }
                eprintln!("Room empty. The owner saw the reader leave. No guest turn.");
                return reply(b'y');
            }
            if may == May::Write && next == b'f' {
                self.copy(folder).await?;
                next = step().await?;
            }
            if may == May::Write && next == b'l' {
                self.owner
                    .until(|w| w.desk.room(id).is_some_and(|room| {
                        room.owner.name == "Harbour"
                            && matches!(room.guests.as_slice(), [g] if g.who.id == guest && g.who.name == "Harbour 2" && g.may == May::Read)
                    }))
                    .await
                    .map_err(|_| "the guest name did not reach the owner")?;
                eprintln!("Room names. Owner Harbour and reader Harbour 2.");
                reply(next)?;
                next = step().await?;
            }
            if may == May::Read && next == b's' {
                let before = std::fs::read(&log).map_err(|_| "first turn")?;
                pause(engine, next).await?;
                if std::fs::read(&log).map_err(|_| "sleep log")? != before {
                    return Err("a turn reached the sleeping engine");
                }
                *engine = visit::engine(device, folder, "Over the relay");
                visit::ready(folder).await?;
                self.owner.until(|w| w.here() && w.listed && w.welcomes == 2).await.map_err(|_| "owner return")?;
                if narrow {
                    self.owner.desk.let_guest(id, guest, May::Read);
                    self.expect(May::Read).await?;
                    eprintln!("The owner withdrew writing before the tab reopened.");
                }
                eprintln!("Engine stopped and restarted. Guest outbox had to wait.");
                reply(b'w')?;
                next = step().await?;
                if next == b'z' && !narrow {
                    self.expect(May::Write).await?;
                    self.owner.desk.end_guest(id, guest);
                    self.owner
                        .until(|w| w.desk.room(id).is_some_and(|r| r.alone()))
                        .await
                        .map_err(|_| "end offline visit")?;
                    reply(b'x')?;
                    if step().await? != b'd' || std::fs::read(&log).map_err(|_| "wake log")? != before {
                        return Err("unexpected agent turn after leaving offline");
                    }
                    eprintln!("Phone left offline. Owner still saw one guest on wake and ended the visit.");
                    return reply(b'y');
                }
            } else if narrow && may == May::Read {
                return Err("expected a sleeping host");
            }
            if next != command {
                return Err("unexpected change of grant");
            }
            if may == May::Read && !narrow {
                self.owner.until(|w| said(w, id, guest, "From the hill") == 1).await.map_err(|_| "guest message")?;
            }
            self.owner.desk.let_guest(id, guest, may);
            self.expect(may).await?;
            reply(command)?;
        }
        if step().await? != b'r' {
            return Err("expected the end of the visit");
        }
        self.owner.until(|w| w.has(id, "The gate is open")).await.map_err(|_| "guest reply")?;
        let peers = device.guests().map_err(|_| "list guests")?;
        let [(peer, grant)] = peers.as_slice() else { return Err("one guest required") };
        let path = device.path(*peer).map_err(|_| "path")?.ok_or("no guest path")?;
        let devices = device.devices().map_err(|_| "list devices")?;
        if !path.relay
            || grant.0 != guest.0
            || !matches!(devices.as_slice(), [one] if one.id == *peer && one.incoming && !one.outgoing)
        {
            return Err("expected only the room on the relay");
        }
        self.owner.desk.end_guest(id, guest);
        self.owner.until(|w| w.desk.room(id).is_some_and(|r| r.alone())).await.map_err(|_| "end visit")?;
        self.owner.say(id, "say After the visit").map_err(|_| "last turn")?;
        self.owner.until(|w| w.has(id, "After the visit")).await.map_err(|_| "last reply")?;
        reply(b'x')?;
        if step().await? != b'd' || said(&self.owner, id, guest, "From the hill") != usize::from(!narrow) {
            return Err("wrong guest message count");
        }
        let log = std::fs::read_to_string(log).map_err(|_| "agent log")?;
        let mut calls = visit::calls(&log);
        if calls.next() != Some("say say Before the invitation")
            || !calls.next().is_some_and(|s| s.starts_with("say ") && s.contains("choose North, South"))
            || !calls.next().is_some_and(|s| s.starts_with("answer ") && s.ends_with(" Picked([1])"))
            || calls.next() != Some("stop")
            || calls.next() != Some("say say After the visit")
            || calls.next().is_some()
        {
            return Err("expected a private turn on each side of one shared turn");
        }
        let message = if narrow { "No queued message" } else { "One message" };
        eprintln!(
            "Guest on a private relay. {message}, one shared turn, South, stop, removal, one later private turn."
        );
        reply(b'y')
    }
}
