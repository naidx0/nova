//! The person's own keys in a test, whose window is never shown and never has the keyboard. In nothing that people get.

use serde_json::{Value, json};

use super::{Page, Pages};
use crate::PageId;
use crate::hand::{clean, key_event};

impl Pages {
    /// One letter as a key, for pages that listen to keys. More of them are put in.
    pub fn types(&self, id: PageId, words: &str) {
        self.by_hand(id, |page| {
            let send = |method, what: Value| page.call("", method, &what, Box::new(|_| {}));
            if words.chars().count() > 1 {
                return send("Input.insertText", json!({ "text": words }));
            }
            send("Input.dispatchKeyEvent", json!({ "type": "keyDown", "text": words, "key": words }));
            send("Input.dispatchKeyEvent", json!({ "type": "keyUp", "key": words }));
        });
    }

    /// A key by its name, `Shift+Tab`.
    pub fn key(&self, id: PageId, name: &str) {
        self.by_hand(id, |page| {
            let mut down = key_event(name).expect("a key");
            let mut up = down.clone();
            down["type"] = json!(if down["text"].is_null() { "rawKeyDown" } else { "keyDown" });
            (up["type"], up["text"]) = (json!("keyUp"), Value::Null);
            for event in [down, up] {
                page.call("", "Input.dispatchKeyEvent", &clean(event), Box::new(|_| {}));
            }
        });
    }

    /// As every touch of theirs it takes the page from an agent.
    fn by_hand(&self, id: PageId, does: impl FnOnce(&Page)) {
        self.with(id, |page| {
            if page.lent() {
                self.0.take(page);
            }
            does(page);
        });
    }
}
