//! Words from what a person says. A system or a small open model stands behind `Ear`; whoever writes the words down does
//! not know which.

/// While somebody speaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// All of it so far. What stood there before can change with the next word.
    Words(String),
    /// Nothing more comes, and why, when that is a fault.
    Over(Option<String>),
}

pub type Said = Box<dyn Fn(Heard) + Send>;

/// It listens. Dropped, it is over at once.
pub trait Ear {
    /// The person has said it all. The last words may still come, and then `Heard::Over`.
    fn ends(&mut self);
}

#[cfg(any(target_os = "macos", test))]
/// After a pause a Mac begins anew with an empty line, and nothing says so. `all` is what stands, and the line it is at.
pub(crate) fn joins((all, line): &mut (String, String), now: &str) -> String {
    let count = |it: &str| it.split_whitespace().count();
    if count(line) > 2 && count(now) * 2 <= count(line) {
        all.push_str(line);
        all.push(' ');
    }
    now.clone_into(line);
    format!("{all}{line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_said_before_a_pause_stays() {
        let mut all = Default::default();
        let mut last = String::new();
        for now in ["Right", "Write to", "Write to Ada that", "Write to Ada that I come.", "At", "At nine"] {
            last = joins(&mut all, now);
        }
        assert_eq!(last, "Write to Ada that I come. At nine");
        assert_eq!(joins(&mut Default::default(), "One"), "One");
    }
}
