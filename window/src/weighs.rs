//! What this window takes in memory, by owner.

#[cfg(test)]
mod tests {
    use stencil_ui::{Key, Modifiers};

    use nova_desk::View;
    use nova_model::Kind;

    use crate::tests::Screen;

    /// Somebody whose Nova takes a lot finds this, and sends the file that opens.
    #[test]
    fn what_takes_the_memory_is_in_a_file_that_opens_and_names_nobody() {
        let mut s = Screen::new();
        s.say(&format!(
            "called The secret payments\nran npm test => {}\nsay The till is broken.",
            "Kim paid 14. ".repeat(40)
        ));
        s.until("an answer", |s| s.says(".answer").contains("till") && s.window.nova.desk.running().is_empty());
        s.key(Key::Char('k'), Modifiers { primary: true, ..Modifiers::default() });
        s.types("what takes memory");
        s.until("it is found", |s| s.says(".hit.on .name") == "What Nova keeps in memory");
        s.key(Key::Enter, Modifiers::default());
        let file = s.folder().join("memory.txt");
        s.until("its tab", |s| {
            let View::Thing(id) = s.window.nova.desk.front() else { return false };
            let it = s.window.nova.desk.thing(id).map(|it| &it.kind);
            matches!(it, Some(Kind::Page { url, .. }) if url.ends_with("memory.txt"))
        });
        let said = std::fs::read_to_string(file).unwrap();
        println!("{said}");
        assert!(said.contains("MB  steps in talks (1)") && said.contains("pieces of the window ("), "{said}");
        for word in ["secret", "Kim", "broken", "npm", s.folder().to_str().unwrap()] {
            assert!(!said.contains(word), "{word} is in {said}");
        }
        s.shots("weighs", &[(1440.0, 900.0), (480.0, 800.0)], 300.0);
    }
}
