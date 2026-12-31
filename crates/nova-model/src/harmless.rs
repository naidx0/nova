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

/// So many words are what somebody wrote, and no longer the word on a button.
const LONG: usize = 5;

impl Sees {
    pub fn is_harmless(&self) -> bool {
        let (name, seen, part) = (words(&self.name), words(&self.words), words(&self.part));
        // In a row a few words are what somebody wrote, as "Your order". One alone can still be a button.
        let part = if self.row && part.len() > 1 { false } else { commands(&part) };
        if name.is_empty() || part || commands(&name) || commands(&seen) || self.sends {
            return false;
        }
        match &*self.role {
            _ if self.away && (asks(&name) || asks(&seen) || asks(&words(&self.part))) => false,
            _ if self.to.is_some() => {
                self.to.as_deref().is_some_and(|to| only_opens(to) && !(self.away && has_key(to)))
            }
            "field" | "password" | "tab" | "tree item" => true,
            // One that opens its list as another thing takes nothing yet.
            "choice" | "list" => self.held || self.opens,
            _ if self.sets() => self.held,
            "pressable" if self.row && name.len() >= LONG => true,
            _ => self.opens || known(&name) && (seen.is_empty() || known(&seen)),
        }
    }

    /// Its press is something that one fills in.
    pub fn sets(&self) -> bool {
        matches!(&*self.role, "checkbox" | "radio" | "option")
    }
}

fn words(name: &str) -> Vec<String> {
    let low = name.to_lowercase();
    low.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty()).map(Into::into).collect()
}

fn is(all: &str, word: &str) -> bool {
    all.split_whitespace().any(|it| it == word)
}

/// Delete, pay, buy, send, cancel and unsubscribe, and what else goes further than reading.
const DOES: &str = "delete remove send pay buy publish transfer cancel order unsubscribe post submit reply share confirm accept \
                    approve decline reject purchase checkout donate subscribe invite follow unfollow connect block report \
                    leave archive apply logout verify activate authorize authorise";
/// The first of them in German, French, Spanish and Portuguese, Italian, and Dutch.
const ELSEWHERE: &str = "löschen entfernen bezahlen zahlen kaufen bestellen senden absenden abschicken stornieren kündigen \
                         abbestellen abmelden \
                         supprimer effacer payer acheter envoyer annuler résilier désabonner désinscrire \
                         eliminar borrar excluir apagar remover pagar comprar enviar cancelar desuscribir desuscribirse \
                         descadastrar \
                         elimina eliminare cancella cancellare paga pagare acquista acquistare compra invia inviare annulla \
                         annullare disdici disiscriviti \
                         verwijder verwijderen betaal betalen koop kopen verzend verzenden verstuur versturen annuleer \
                         annuleren opzeggen uitschrijven afmelden";

/// To confirm and to approve, in the same.
const CONFIRMS: &str = "bestätigen bestätige genehmigen freigeben aktivieren zustimmen confirmer confirmez approuver valider \
                        activer confirmar confirma aprobar aprovar autorizar activar ativar conferma confermare approva \
                        approvare attiva bevestig bevestigen goedkeuren activeren";

/// It is told to do what goes further than reading. A long name is somebody's words, where only the first one can tell that.
fn commands(words: &[String]) -> bool {
    let those = if words.len() < LONG { words } else { &words[..1] };
    let two = |a: &str, b: &str| those.windows(2).any(|it| it[0] == a && it[1] == b);
    those.iter().any(|it| is(DOES, it) || is(CONFIRMS, it) || is(ELSEWHERE, it))
        || two("log", "out")
        || two("sign", "out")
        || (two("close", "account") || two("my", "account") && is("close", &those[0]))
}

/// The end of a letter asks for this, in however many words: "Please approve this sign-in now". To open it is to say yes.
fn asks(words: &[String]) -> bool {
    const ASKS: &str = "approve accept confirm verify validate activate authorize authorise allow grant agree decline reject \
                        deny unsubscribe revoke deactivate delete remove cancel pay buy";
    words.iter().any(|it| is(ASKS, it) || is(CONFIRMS, it) || is(ELSEWHERE, it))
}

/// Every word of it is one of these, so nothing hides behind it: "Close" is, and "Close issue" is not.
fn known(words: &[String]) -> bool {
    const SHOWS: &str = "search find next previous prev back forward open close show hide view see more less expand collapse \
                         menu filter filters sort load refresh read";
    const WITH: &str = "all the a an of to in by and as page pages result results menu dialog window panel sidebar navigation \
                        list table tab tabs item items message messages talk talks conversation conversations comment comments \
                        notification notifications detail details option options date name newest oldest older newer unread \
                        text";
    words.iter().any(|it| is(SHOWS, it))
        && words.iter().all(|it| is(SHOWS, it) || is(WITH, it) || it.chars().all(|c| c.is_ascii_digit()))
}

/// To open an address is free, but for one that says itself that it does something: the link at the end of a letter. Each of its
/// parts is read as a name is, so an article about how to pay is one to read.
pub fn only_opens(address: &str) -> bool {
    const DOES: &str = "delete remove unsubscribe logout signout deactivate disable confirm accept approve decline reject cancel \
                        pay buy purchase send transfer subscribe revoke add verify activate authorize authorise";
    let path = address.split_once("://").map_or(address, |it| it.1).split_once(['/', '?', '#']).map_or("", |it| it.1);
    let does = |part: &str| {
        let words = words(part);
        let those = if words.len() < LONG { &words[..] } else { &words[..1] };
        those.iter().any(|it| is(DOES, it) || is(CONFIRMS, it) || is(ELSEWHERE, it))
            || those.windows(2).any(|it| matches!(&*it[0], "log" | "sign") && it[1] == "out")
    };
    !path.split(['/', '?', '#', '&', '=', ';']).any(does)
}

/// Something in it looks like a key that was made for this one letter, or it says whose letter it was. Whoever opens such an
/// address has answered. Names of articles are words with a number here and there; a key is letters and digits by turns.
pub fn has_key(address: &str) -> bool {
    let rest = address.split_once("://").map_or(address, |it| it.1).split_once(['/', '?', '#']).map_or("", |it| it.1);
    let mut plain = String::with_capacity(rest.len());
    let mut all = rest.chars();
    while let Some(it) = all.next() {
        if it == '%' {
            // `%40` is the sign of an address of mail, and any other one is nothing of a word.
            let sign: String = all.by_ref().take(2).collect();
            plain.push(if sign == "40" { '@' } else { ' ' });
        } else {
            plain.push(it);
        }
    }
    let mail = |part: &str| part.split_once('@').is_some_and(|it| !it.0.is_empty() && !it.1.is_empty());
    let parts = |of: &[char]| plain.split(of).map(str::to_owned).collect::<Vec<_>>();
    parts(&['/', '?', '#', '&', '=', ';', ' ']).iter().any(|it| mail(it))
        || plain.split(|it: char| !it.is_alphanumeric()).any(is_key)
}

fn is_key(piece: &str) -> bool {
    let (long, letters) = (piece.chars().count(), piece.chars().any(char::is_alphabetic));
    let digits = piece.chars().any(|it| it.is_ascii_digit());
    let turns = piece.chars().zip(piece.chars().skip(1));
    let turns = turns.filter(|(a, b)| a.is_numeric() != b.is_numeric() || a.is_lowercase() && b.is_uppercase());
    match turns.count() {
        0 => long >= if letters { 25 } else { 16 },
        1 => long >= 10 && digits,
        _ => long >= 6,
    }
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

/// Whether a key only moves, or writes into a field. Enter sends in most of them, and elsewhere a letter can be anything.
pub fn is_free_key(name: &str, at: At) -> bool {
    let low: String = name.to_lowercase().split_whitespace().collect();
    // A plus can be the key itself.
    let (held, last) = low.rsplit_once('+').filter(|it| !it.1.is_empty()).unwrap_or(("", &low));
    let only = |those: &str| held.split('+').all(|it| it.is_empty() || is(those, it));
    if is("tab escape esc", last) {
        return only("shift");
    }
    if is("arrowup arrowdown arrowleft arrowright home end pageup pagedown", last) {
        return at != At::Sets && only("shift ctrl control meta cmd");
    }
    let all = matches!(last, "a" | "z") && only("ctrl control meta cmd");
    match (at, last) {
        (At::Elsewhere | At::Sets, _) => false,
        (At::Search, "enter") => held.is_empty(),
        (_, "enter" | "return") => false,
        _ => all || only("shift"),
    }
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
