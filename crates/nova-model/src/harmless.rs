//! What a run of a routine may press on a page while nobody sits there. A press says what it does by nothing but its words, and
//! those are the page's. So only what is known to be harmless is free, and what nobody can read is not.

/// What can be seen of a press without doing it.
#[derive(Clone, Debug, Default)]
pub struct Sees {
    /// Nova's word for what it is, as an agent reads it: `button`, `link`, `field`.
    pub role: String,
    /// What a reader of the screen says of it, and what stands on it. They can differ.
    pub name: String,
    pub words: String,
    /// What stands on the smallest thing that the press meets in it.
    pub part: String,
    /// The address that it leads to.
    pub to: Option<String>,
    /// That is another site, and here one is signed in as the person: a letter of theirs, say.
    pub away: bool,
    /// It only shows what belongs to it, a menu or the rest of a text.
    pub opens: bool,
    /// It is one row of a list, as a talk in a mailbox.
    pub row: bool,
    /// It hands over what somebody filled in.
    pub sends: bool,
    /// It stands in a form that is handed over by a press of its own. Anywhere else a site takes a tick at once.
    pub held: bool,
}

impl Sees {
    pub fn is_harmless(&self) -> bool {
        true
    }

    /// Its press is something that one fills in.
    pub fn sets(&self) -> bool {
        matches!(&*self.role, "checkbox" | "radio" | "option")
    }
}

pub fn only_opens(_address: &str) -> bool {
    true
}

pub fn has_key(_address: &str) -> bool {
    false
}

/// Where the keyboard is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// Enter only looks there.
    Search,
    Field,
    /// A key that moves sets it: a slider, a list of choices.
    Sets,
    Elsewhere,
}

pub fn is_free_key(_name: &str, _at: At) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sees(role: &str, name: &str) -> Sees {
        Sees { role: role.into(), name: name.into(), ..Sees::default() }
    }

    /// Whoever adds a word to the free ones reads this first.
    #[test]
    fn only_what_is_known_to_be_harmless_is_free() {
        for name in [
            "Search",
            "Next page",
            "Show more results",
            "Close dialog",
            "Open conversation",
            "Page 2 next",
            "Load older messages",
        ] {
            assert!(sees("button", name).is_harmless(), "{name}");
        }
        for name in [
            "Send",
            "Post",
            "Pay now",
            "Delete",
            "",
            "  ",
            "...",
            "Senden",
            "削除",
            "Save",
            "OK",
            "Yes",
            "Close issue",
            "Open dispute",
            "Mark as read",
            "Close account",
            "Close my account",
            "2",
            "Read and accept",
            "Like",
        ] {
            assert!(!sees("button", name).is_harmless(), "{name}");
        }
        for role in ["menu item", "switch", "slider", "pressable"] {
            assert!(!sees(role, "Weekly mail").is_harmless(), "{role}");
        }
        for role in ["tab", "tree item", "field"] {
            assert!(sees(role, "Weekly mail").is_harmless() && !sees(role, "Delete").is_harmless(), "{role}");
        }
        assert!(Sees { opens: true, ..sees("button", "Ada Lovelace") }.is_harmless());
        assert!(!Sees { opens: true, ..sees("button", "Send") }.is_harmless());
    }

    /// A site takes a tick at once where no form holds it.
    #[test]
    fn what_one_sets_is_free_only_in_a_form_that_is_sent_by_itself() {
        for role in ["checkbox", "radio", "option", "choice", "list"] {
            assert!(!sees(role, "Weekly mail").is_harmless(), "{role}");
            assert!(Sees { held: true, ..sees(role, "Weekly mail") }.is_harmless(), "{role}");
            assert!(!Sees { held: true, ..sees(role, "Delete all") }.is_harmless(), "{role}");
        }
        assert!(!Sees { held: true, ..sees("switch", "Weekly mail") }.is_harmless(), "a switch never waits");
    }

    #[test]
    fn a_harmless_word_hides_no_other_one_and_sends_no_form() {
        assert!(Sees { words: "More".into(), ..sees("button", "Show more") }.is_harmless());
        for words in ["Send", "Pay 4 euros", "Yes, all of it"] {
            assert!(!Sees { words: words.into(), ..sees("button", "Show more") }.is_harmless(), "{words}");
        }
        let part = Sees { part: "Archive".into(), ..sees("tree item", "Letters from Ada") };
        assert!(!part.is_harmless(), "a button without a role in a row");
        assert!(!Sees { sends: true, ..sees("button", "Next") }.is_harmless());
    }

    #[test]
    fn a_link_opens_unless_its_words_or_its_address_do_something() {
        let link = |name: &str, to: &str| Sees { to: Some(to.into()), ..sees("link", name) }.is_harmless();
        assert!(
            link("Ada Lovelace", "https://a.example/in/ada")
                && link("Ada: can you send me the plan?", "https://a.example/talk/4")
        );
        for name in ["Delete", "Unsubscribe", "Pay now", "Log out", "Send now to everybody in this list", ""] {
            assert!(!link(name, "https://a.example/x"), "{name}");
        }
        for to in [
            "https://a.example/mail?do=unsubscribe",
            "https://a.example/items/4/delete",
            "https://a.example?remove",
            "https://a.example/shop/?add-to-cart=55",
            "https://a.example/order/confirm?key=8",
            "https://a.example/sign-out",
            "https://a.example/konto/abmelden",
        ] {
            assert!(!link("here", to), "{to}");
        }
        // The house can be called anything, and an article can be about anything.
        for to in ["https://remove.example/", "https://a.example/how-to-pay-a-large-bill", "https://a.example/orders/7"]
        {
            assert!(link("Home", to), "{to}");
        }
        // Without an address it is a button.
        assert!(!sees("link", "Ada Lovelace").is_harmless());
    }

    /// A letter in a mailbox: its link needs no form and no script, and whoever opens it has said yes.
    #[test]
    fn a_link_out_of_a_letter_is_free_only_when_it_asks_nothing_and_has_no_key() {
        let link = |name: &str, to: &str, away| Sees { to: Some(to.into()), away, ..sees("link", name) }.is_harmless();
        let article = "https://news.example/2026/12/30/why-the-ferry-to-oslo-is-late-again?utm_source=letter";
        for (name, to) in [
            ("Why the ferry to Oslo is late again", article),
            ("Read it", "https://news.example/story/48213977"),
            ("All stories", "https://news.example/"),
            ("The new iPhone", "https://news.example/iphone15-and-covid19.html"),
        ] {
            assert!(link(name, to, true), "{name} {to}");
        }
        for name in
            ["Approve this sign-in", "Yes, please approve this sign-in now", "Confirm", "Unsubscribe", "Verify it"]
        {
            assert!(!link(name, article, true), "{name}");
        }
        for to in [
            "https://shop.example/a?t=8fK2Lq9ZxW",
            "https://shop.example/l/3f2a9b8c1d2e4f",
            "https://shop.example/x/6f1c2b9e-8d4a-4c5b-9e7f-0a1b2c3d4e5f",
            "https://click.example/CL0/aGVsbG8gd29ybGQ-_x/1",
            "https://shop.example/hello?for=ada@letters.example",
            "https://shop.example/hello?for=ada%40letters.example",
            "https://shop.example/go/1234567890123456",
            "https://bit.example/3xYzAb1",
        ] {
            assert!(!link("Your day", to, true), "{to}");
            assert!(link("Your day", to, false), "on its own site that is how a page is called: {to}");
        }
    }

    /// Delete, pay, buy, send, cancel and unsubscribe, and nothing that only has such a word in it.
    #[test]
    fn a_link_that_does_something_is_known_in_seven_languages() {
        let link = |name: &str| Sees { to: Some("https://a.example/x".into()), ..sees("link", name) }.is_harmless();
        for name in [
            "Konto löschen",
            "Jetzt bezahlen",
            "Newsletter abbestellen",
            "Se désabonner",
            "Payer",
            "Supprimer le compte",
            "Cancelar suscripción",
            "Enviar",
            "Excluir conta",
            "Comprar agora",
            "Annulla ordine",
            "Paga ora",
            "Nu betalen",
            "Uitschrijven",
        ] {
            assert!(!link(name), "{name}");
        }
        for name in ["Nachrichten", "Die Kaufleute", "Actualités", "Pagamentos", "Notizie", "Bestellungen", "Berichten"]
        {
            assert!(link(name), "{name}");
        }
    }

    #[test]
    fn a_row_of_a_list_opens_and_the_button_in_it_does_not_by_itself() {
        let row = |name: &str| Sees { row: true, ..sees("pressable", name) }.is_harmless();
        assert!(row("Ada Lovelace 9:14 Shall we meet and send the plan?"));
        assert!(!row("Send all of it to everybody now") && !row("Ada Lovelace") && !row("Accept"));
        let met =
            |part: &str| Sees { part: part.into(), row: true, ..sees("pressable", "Ada Lovelace 9:14 Your order") };
        assert!(met("Your order").is_harmless() && met("9:14").is_harmless() && !met("Archive").is_harmless());
        assert!(!sees("pressable", "Ada Lovelace 9:14 Shall we meet?").is_harmless());
    }

    #[test]
    fn keys_move_and_write_and_enter_only_searches() {
        for name in ["Tab", "Escape", "ArrowDown", "Shift+Tab", "PageDown"] {
            assert!([At::Search, At::Field, At::Elsewhere].into_iter().all(|at| is_free_key(name, at)), "{name}");
        }
        assert!(!is_free_key("ArrowDown", At::Sets) && is_free_key("Tab", At::Sets) && !is_free_key(" ", At::Sets));
        assert!(is_free_key("Enter", At::Search));
        for at in [At::Field, At::Sets, At::Elsewhere] {
            assert!(
                !is_free_key("Enter", at) && !is_free_key(" enter ", at) && !is_free_key("Ctrl+Enter", at),
                "{at:?}"
            );
        }
        assert!(!is_free_key("Ctrl+Enter", At::Search));
        for name in ["a", "Backspace", "Ctrl+A", "Shift+B", "+"] {
            assert!(is_free_key(name, At::Field) && !is_free_key(name, At::Elsewhere), "{name}");
        }
        assert!(
            !is_free_key("Ctrl+S", At::Field) && !is_free_key("Alt+D", At::Field) && !is_free_key("Alt+Tab", At::Field)
        );
    }
}
