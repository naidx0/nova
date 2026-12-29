use serde_json::{Value, json};

#[derive(Default)]
pub struct Frames {
    pub shown: Value,
    pub waiting: bool,
}

impl Frames {
    /// A rejected frame will never be marked drawn. Discard its splice base.
    pub fn resync(&mut self) {
        *self = Self::default();
    }

    pub fn full(&self) -> bool {
        self.shown.is_null()
    }
}

pub fn status(view: &mut Value, current: Option<&str>) {
    let cached = view["saved"] == true;
    view["saved"] = json!(cached);
    if let Some(state) = current {
        view["reach"] = json!(state);
    }
    // The link can be up while the first fresh history is still on its way.
    if cached && view["reach"] == "Here" {
        view["reach"] = json!("Connecting");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connected_before_the_replay_is_still_a_cached_page() {
        let mut view = json!({"reach":"Connecting","saved":true});
        status(&mut view, Some("Here"));
        assert_eq!(view["reach"], "Connecting");
        assert_eq!(view["saved"], true);
        status(&mut view, Some("Away"));
        assert_eq!(view["reach"], "Away");
        let mut live = json!({});
        status(&mut live, Some("Here"));
        assert_eq!(live["reach"], "Here");
        assert_eq!(live["saved"], false, "must clear a stale indication in sparse deltas");
    }

    #[test]
    fn rejected_splice_does_not_need_an_acknowledgement() {
        let mut frames = Frames { shown: json!({"rows":[{"id":42}]}), waiting: true };
        assert!(!frames.full());
        frames.resync();
        assert!(!frames.waiting);
        assert!(frames.full());
        assert!(frames.shown.is_null());
    }
}
