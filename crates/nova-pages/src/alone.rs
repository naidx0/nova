//! What a program may press on a page while nobody sits at its agent. A press says what it does by nothing but its words, so
//! only what is known to be harmless is free, and what nobody can read is not.

use crate::hand::grave;

/// What can be seen of a press without doing it.
#[derive(Default)]
pub struct Sees {
    /// Our word for what it is, see `look`.
    pub role: String,
    pub name: String,
    /// The address that it leads to.
    pub to: Option<String>,
    /// It only shows what belongs to it, a menu or the rest of a text.
    pub opens: bool,
    /// It is one row of a list, as a talk in a mailbox.
    pub row: bool,
}

/// So many words are what somebody wrote, and no longer the word on a button.
const LONG: usize = 5;

impl Sees {
    pub fn harmless(&self) -> bool {
        let words = words(&self.name);
        if words.is_empty() || commands(&words) {
            return false;
        }
        match &*self.role {
            _ if self.to.is_some() => self.to.as_deref().is_some_and(opens),
            "field" | "password" | "choice" | "list" | "checkbox" | "radio" | "tab" | "option" | "tree item" => true,
            "pressable" if self.row && words.len() >= LONG => true,
            _ => self.opens || known(&words),
        }
    }

    /// As the person reads it in the question.
    pub fn says(&self) -> String {
        match &*self.name {
            "" => "Press a button without a name".into(),
            name => format!("Press {}", quoted(name)),
        }
    }
}

pub fn quoted(name: &str) -> String {
    let name = crate::look::one_line(name).replace('"', "'");
    let short: String = name.chars().take(60).collect();
    if short.len() < name.len() { format!("\"{short}...\"") } else { format!("\"{short}\"") }
}

fn words(name: &str) -> Vec<String> {
    let low = name.to_lowercase();
    low.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty()).map(Into::into).collect()
}

/// It is told to do what goes further than reading. A long name is somebody's words, where only the first one can tell that.
fn commands(words: &[String]) -> bool {
    const MORE: &str = " post submit reply share confirm accept approve decline reject purchase checkout donate subscribe \
                        invite follow unfollow connect block report leave archive apply logout ";
    /// Delete, pay, buy, send, cancel and unsubscribe in German, French, Spanish and Portuguese, Italian, and Dutch.
    const ELSEWHERE: &str = " löschen entfernen bezahlen zahlen kaufen bestellen senden absenden abschicken stornieren kündigen \
                             abbestellen abmelden \
                             supprimer effacer payer acheter envoyer annuler résilier désabonner désinscrire \
                             eliminar borrar excluir apagar remover pagar comprar enviar cancelar desuscribir desuscribirse \
                             descadastrar \
                             elimina eliminare cancella cancellare paga pagare acquista acquistare compra invia inviare \
                             annulla annullare disdici disiscriviti \
                             verwijder verwijderen betaal betalen koop kopen verzend verzenden verstuur versturen annuleer \
                             annuleren opzeggen uitschrijven afmelden ";
    let those = if words.len() < LONG { words } else { &words[..1] };
    let more = those.iter().any(|it| [MORE, ELSEWHERE].iter().any(|all| all.contains(&format!(" {it} "))));
    more || grave(&those.join(" ")).is_some()
        || matches!(those, [log, out, ..] if (log == "log" || log == "sign") && out == "out")
}

/// Every word of it is one of these, so nothing hides behind it: "Close" is, and "Close issue" is not.
fn known(words: &[String]) -> bool {
    const DOES: &str = " search find next previous prev back forward open close show hide view see more less expand collapse \
                        menu filter filters sort load refresh read ";
    const WITH: &str = " all the a an of to in by and as page pages result results menu dialog window panel sidebar navigation \
                        list table tab tabs item items message messages talk talks conversation conversations comment \
                        comments notification notifications detail details option options date name newest oldest older newer \
                        unread text ";
    let is = |all: &str, word: &str| all.contains(&format!(" {word} "));
    words.iter().any(|it| is(DOES, it))
        && words.iter().all(|it| is(DOES, it) || is(WITH, it) || it.chars().all(|c| c.is_ascii_digit()))
}

/// To open an address is free, but for one that says itself that it does something: the link at the end of a letter.
pub fn opens(address: &str) -> bool {
    const DOES: [&str; 6] = ["delete", "remove", "unsubscribe", "logout", "signout", "deactivate"];
    let path = address.split_once("://").map_or(address, |it| it.1).split_once(['/', '?']).map_or("", |it| it.1);
    !words(path).iter().any(|it| DOES.contains(&&**it))
}

/// Where the keyboard is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum At {
    /// Enter only looks there.
    Search,
    Field,
    Elsewhere,
}

/// Whether a key moves, or writes into a field. Enter sends in most of them, and elsewhere a letter can be anything.
pub fn key(name: &str, at: At) -> bool {
    let low: String = name.to_lowercase().split_whitespace().collect();
    // A plus can be the key itself.
    let (held, last) = low.rsplit_once('+').filter(|it| !it.1.is_empty()).unwrap_or(("", &low));
    let only = |those: &[&str]| held.split('+').all(|it| it.is_empty() || those.contains(&it));
    const MOVES: [&str; 11] = [
        "tab",
        "escape",
        "esc",
        "arrowup",
        "arrowdown",
        "arrowleft",
        "arrowright",
        "home",
        "end",
        "pageup",
        "pagedown",
    ];
    if MOVES.contains(&last) {
        return only(&["shift", "ctrl", "control", "meta", "cmd"]);
    }
    let all = matches!(last, "a" | "z") && only(&["ctrl", "control", "meta", "cmd"]);
    match (at, last) {
        (At::Elsewhere, _) => false,
        (At::Search, "enter") => held.is_empty(),
        (_, "enter" | "return") => false,
        _ => all || only(&["shift"]),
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
            assert!(sees("button", name).harmless(), "{name}");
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
            "2",
            "Read and accept",
            "Like",
        ] {
            assert!(!sees("button", name).harmless(), "{name}");
        }
        for role in ["menu item", "switch", "slider", "pressable"] {
            assert!(!sees(role, "Weekly mail").harmless(), "{role}");
        }
        for role in ["tab", "option", "checkbox", "radio", "choice"] {
            assert!(sees(role, "Weekly mail").harmless() && !sees(role, "Delete").harmless(), "{role}");
        }
        assert!(Sees { opens: true, ..sees("button", "Ada Lovelace") }.harmless());
        assert!(!Sees { opens: true, ..sees("button", "Send") }.harmless());
    }

    #[test]
    fn a_link_opens_unless_its_words_or_its_address_do_something() {
        let link = |name: &str, to: &str| Sees { to: Some(to.into()), ..sees("link", name) }.harmless();
        assert!(
            link("Ada Lovelace", "https://a.example/in/ada")
                && link("Ada: can you send me the plan?", "https://a.example/talk/4")
        );
        for name in ["Delete", "Unsubscribe", "Pay now", "Log out", "Send now to everybody in this list", ""] {
            assert!(!link(name, "https://a.example/x"), "{name}");
        }
        assert!(
            !link("here", "https://a.example/mail?do=unsubscribe")
                && !link("this one", "https://a.example/items/4/delete")
        );
        // The house can be called anything.
        assert!(link("Home", "https://remove.example/"));
        // Without an address it is a button.
        assert!(!sees("link", "Ada Lovelace").harmless());
    }

    /// Delete, pay, buy, send, cancel and unsubscribe, and nothing that only has such a word in it.
    #[test]
    fn a_link_that_does_something_asks_in_seven_languages() {
        let link = |name: &str| Sees { to: Some("https://a.example/x".into()), ..sees("link", name) }.harmless();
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
        let row = |name: &str| Sees { row: true, ..sees("pressable", name) }.harmless();
        assert!(row("Ada Lovelace 9:14 Shall we meet and send the plan?"));
        assert!(!row("Send all of it to everybody now") && !row("Ada Lovelace") && !row("Accept"));
        assert!(!sees("pressable", "Ada Lovelace 9:14 Shall we meet?").harmless());
    }

    #[test]
    fn keys_move_and_write_and_enter_only_searches() {
        for name in ["Tab", "Escape", "ArrowDown", "Shift+Tab", "PageDown"] {
            assert!([At::Search, At::Field, At::Elsewhere].into_iter().all(|at| key(name, at)), "{name}");
        }
        assert!(key("Enter", At::Search) && !key("Enter", At::Field) && !key("Enter", At::Elsewhere));
        assert!(!key("Ctrl+Enter", At::Search) && !key("Ctrl+Enter", At::Field) && !key(" enter ", At::Field));
        for name in ["a", "Backspace", "Ctrl+A", "Shift+B", "+"] {
            assert!(key(name, At::Field) && !key(name, At::Elsewhere), "{name}");
        }
        assert!(!key("Ctrl+S", At::Field) && !key("Alt+D", At::Field));
    }

    #[test]
    fn the_question_has_one_short_line_of_the_page() {
        assert_eq!(sees("button", "Send\n \"now\"").says(), "Press \"Send 'now'\"");
        assert_eq!(sees("button", "").says(), "Press a button without a name");
        assert!(sees("button", &"a".repeat(500)).says().len() < 80);
    }
}
