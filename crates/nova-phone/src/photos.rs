//! Photos travel only on the road of the talk that owns them.
use super::Links;
use base64::prelude::{BASE64_STANDARD, Engine};
use nova_desk::{Desk, Reach};
use nova_model::{
    Down, Get, Got, ThingId, Up,
    changes::{AskChanges, GotChanges, Holds},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::VecDeque;

const PHOTO: usize = 4 << 20;
const FIRST: u64 = 1 << 45;

fn jpeg(data: &str) -> Option<Vec<u8>> {
    if data.len() > PHOTO.div_ceil(3) * 4 {
        return None;
    }
    let bytes = BASE64_STANDARD.decode(data).ok()?;
    (bytes.len() <= PHOTO && bytes.starts_with(&[0xff, 0xd8, 0xff]) && bytes.ends_with(&[0xff, 0xd9])).then_some(bytes)
}

pub fn attach(desk: &mut Desk, thread: ThingId, data: &str) -> Result<(), &'static str> {
    if desk.front().thing() != Some(thread)
        || desk.nova().is_none()
        || desk.computer_for(thread).is_none_or(|c| c.room || c.reach != Reach::Here)
        || desk.thing(thread).is_some_and(|t| t.inside)
    {
        return Err("Connect to this computer to add a photo.");
    }
    if desk.paper(thread).files.len() + desk.gives(thread).count() >= 8 {
        return Err("Attach up to eight photos.");
    }
    let bytes = jpeg(data).ok_or("Choose a JPEG up to 4 MB.")?;
    let mut index = 1;
    let name = loop {
        let candidate = format!("Photo {index}.jpg");
        if !desk.gives(thread).any(|it| it == candidate)
            && !desk.paper(thread).files.iter().any(|file| desk.is_called(file) == candidate)
        {
            break candidate;
        }
        index += 1;
    };
    desk.give(thread, name, bytes);
    Ok(())
}

pub fn detach(desk: &mut Desk, thread: ThingId, n: usize, name: &str) -> Result<(), &'static str> {
    let mut files = desk.paper(thread).files.to_vec();
    if desk.front().thing() != Some(thread) || files.get(n).is_none_or(|file| desk.is_called(file) != name) {
        return Err("That attachment changed.");
    }
    files.remove(n);
    desk.attach(thread, files);
    Ok(())
}

#[derive(Deserialize)]
pub struct Request {
    thread: ThingId,
    row: String,
    file: String,
    request: u32,
}

impl Request {
    fn visible(&self, view: &Value) -> bool {
        view["current"] == json!(self.thread)
            && view["rows"].as_array().is_some_and(|rows| {
                rows.iter().any(|r| {
                    r["id"] == self.row
                        && r["made"].as_array().is_some_and(|items| {
                            items.iter().any(|it| it["kind"] == "Picture" && it["file"] == self.file)
                        })
                })
            })
    }

    fn reply(&self, picture: Option<&str>) -> Value {
        json!({"thread":self.thread,"row":self.row,"file":self.file,"request":self.request,"picture":picture,
            "says":picture.is_none().then_some("Picture unavailable.")})
    }
}

#[derive(Default)]
pub struct Pictures {
    queue: VecDeque<(Request, bool)>,
    active: Option<(String, Request)>,
    ready: Option<Value>,
    id: u64,
}

impl Pictures {
    pub fn add(&mut self, request: Request, small: bool) {
        if self.queue.len() >= 32 {
            self.queue.pop_back();
        }
        if small { self.queue.push_back((request, true)) } else { self.queue.push_front((request, false)) }
    }

    // A single picture may cross the link at a time. Do not queue decoded images behind a slow drawing surface.
    pub fn pump(&mut self, desk: &Desk, links: &Links, shown: &Value) {
        if self.active.as_ref().is_some_and(|(_, r)| desk.front().thing() != Some(r.thread)) {
            self.active = None;
        }
        if self.active.is_some() || self.ready.is_some() {
            return;
        }
        while let Some((r, small)) = self.queue.pop_front() {
            if desk.front().thing() != Some(r.thread) {
                continue;
            }
            if r.visible(shown)
                && desk.nova().is_some()
                && let Some(c) = desk.computer_for(r.thread)
                && c.reach == Reach::Here
                && !c.room
                && let Some(road) = desk.road_of(r.thread)
                && let Some(tx) = links.up.get(road)
            {
                let path = r.file.clone();
                let ask = if small {
                    AskChanges::Small { thing: r.thread, path }
                } else {
                    AskChanges::File { thing: r.thread, path }
                };
                self.id += 1;
                let up = Up::Get { id: FIRST + self.id, get: Get::Changes(ask) };
                if tx.send((desk.host_on(road), up)).is_ok() {
                    self.active = Some((road.into(), r));
                    return;
                }
            }
            self.ready = Some(r.reply(None));
            break;
        }
    }

    pub fn hear(&mut self, road: &str, event: &Down) -> bool {
        let own = self.active.as_ref().is_some_and(|(at, _)| at == road);
        if own && matches!(event, Down::Bye { .. } | Down::Welcome { .. }) {
            self.ready = self.active.take().map(|(_, request)| request.reply(None));
        }
        let Down::Got { id, got } = event else { return false };
        if *id < FIRST {
            return false;
        }
        if *id == FIRST + self.id
            && own
            && let Some((_, r)) = self.active.take()
        {
            let picture = match got {
                Ok(Got::Changes(GotChanges::File(file)))
                    if file.holds == Holds::Picture
                        && !file.inside.is_empty()
                        && file.inside.len() <= ((8usize << 20).div_ceil(3) * 4) =>
                {
                    Some(file.inside.as_str())
                }
                _ => None,
            };
            self.ready = Some(r.reply(picture));
        }
        true
    }

    pub fn ready(&self) -> bool {
        self.ready.is_some()
    }
    pub fn take(&mut self) -> Option<Value> {
        self.ready.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nova_model::changes::Paper;

    fn request(thread: ThingId, number: u32) -> Request {
        Request { thread, request: number, row: "one".into(), file: "image.jpg".into() }
    }

    #[test]
    fn pictures_only_come_from_the_named_row_of_the_current_thread() {
        let thread = ThingId::new();
        let r = request(thread, 3);
        let mut view = json!({"current":thread,"rows":[{"id":"one","made":[{"kind":"Picture","file":"image.jpg"}]}]});
        assert!(r.visible(&view));
        view["rows"][0]["made"][0]["file"] = json!("different.png");
        assert!(!r.visible(&view));
        view["rows"][0]["made"][0]["file"] = json!("image.jpg");
        view["rows"][0]["id"] = json!("two");
        assert!(!r.visible(&view));
        view["rows"][0]["id"] = json!("one");
        view["current"] = json!(ThingId::new());
        assert!(!r.visible(&view));
    }

    #[test]
    fn a_full_view_goes_before_thumbnails_and_only_the_matching_road_can_reply() {
        let thread = ThingId::new();
        let mut pictures = Pictures::default();
        for n in 0..50 {
            pictures.add(request(thread, n), true);
        }
        pictures.add(request(thread, 51), false);
        assert_eq!(pictures.queue.len(), 32);
        let Some((next, false)) = pictures.queue.pop_front() else { panic!("full view first") };
        pictures.active = Some(("Studio".into(), next));
        pictures.id = 7;
        let reply = |id| Down::Got {
            id: FIRST + id,
            got: Ok(Got::Changes(GotChanges::File(Box::new(Paper {
                inside: "AA==".into(),
                holds: Holds::Picture,
                ..Paper::default()
            })))),
        };
        assert!(pictures.hear("Other", &reply(7)));
        assert!(pictures.hear("Studio", &reply(6)));
        assert!(!pictures.ready());
        assert!(pictures.hear("Studio", &reply(7)));
        let result = pictures.take().expect("reply");
        assert_eq!(result["request"], 51);
        assert_eq!(result["picture"], "AA==");
        assert!(pictures.take().is_none());
    }

    #[test]
    fn oversize_or_damaged_photos_are_declined_before_transfer() {
        assert!(jpeg(&"a".repeat(PHOTO.div_ceil(3) * 4 + 1)).is_none());
        assert!(jpeg(&BASE64_STANDARD.encode([0xff, 0xd8, 0xff, 0])).is_none());
        assert!(jpeg(&BASE64_STANDARD.encode(b"not an image")).is_none());
    }
}
