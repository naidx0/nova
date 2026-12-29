//! A page that is looked at where it is not: pictures of it go there.

use std::rc::Rc;

use serde_json::{Value, json};

use super::both::{Page, Timer};
use crate::{News, Watch};

impl Page {
    /// Nothing is drawn or sent while the page stands still: the engine makes a picture when something changed, and the
    /// next one only when the last was taken.
    pub fn watch(self: &Rc<Self>, watch: Option<Watch>) {
        if self.watch.replace(watch) == watch {
            return;
        }
        self.shared.note(|board| board.seen = self.placed() || watch.is_some());
        self.believes();
        if watch.is_none() {
            self.fire("", "Page.stopScreencast", &json!({}));
            return self.rest();
        }
        self.wake();
        self.cast();
    }

    /// Also for each new document: one of another site is drawn by another program, which knows nothing of this.
    pub fn cast(&self) {
        let Some(Watch { wide, high, .. }) = self.watch.get() else { return };
        let how = json!({ "format": "jpeg", "quality": 70, "maxWidth": wide, "maxHeight": high });
        self.fire("", "Page.startScreencast", &how);
    }

    pub fn seen(&self, what: &Value) {
        let (Some(watch), Some(inner)) = (self.watch.get(), self.up.upgrade()) else { return };
        self.frame.set(what["sessionId"].as_i64());
        if self.last.take() {
            self.taken();
        } else {
            inner.timer(self.id, Timer::Seen, watch.every);
        }
        let size = ["deviceWidth", "deviceHeight"].map(|side| what["metadata"][side].as_f64().unwrap_or_default());
        if let Some(jpeg) = what["data"].as_str() {
            self.tell(News::Seen { jpeg: jpeg.into(), size });
        }
    }

    /// Time for the next picture. When none came since, the page is at rest; what changed while the last one was on its
    /// way is in none, so it is asked for one more.
    pub fn rang(&self) {
        let (Some(watch), Some(inner)) = (self.watch.get(), self.up.upgrade()) else { return };
        if self.frame.get().is_some() {
            self.taken();
            inner.timer(self.id, Timer::Seen, watch.every);
        } else {
            self.last.set(true);
            self.fire("", "Page.stopScreencast", &json!({}));
            self.cast();
        }
    }

    fn taken(&self) {
        if let Some(frame) = self.frame.take() {
            self.fire("", "Page.screencastFrameAck", &json!({ "sessionId": frame }));
        }
    }
}
