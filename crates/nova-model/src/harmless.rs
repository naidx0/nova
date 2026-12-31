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
    /// What else one sees on it, each by itself: the words of a picture, and those that only the style of the page writes.
    pub also: Vec<String>,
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
    /// The press meets more than this: it lies in another thing that one presses, or on a picture without a word.
    pub more: bool,
}

/// So many words are what somebody wrote, and no longer the word on a button.
const LONG: usize = 5;
/// With fewer words than this a name can be a command in a language that nobody here knows.
const FEW: usize = 3;

impl Sees {
    pub fn is_harmless(&self) -> bool {
        let (name, seen, part) = (words(&self.name), words(&self.words), words(&self.part));
        let also: Vec<_> = self.also.iter().map(|it| words(it)).filter(|it| !it.is_empty()).collect();
        let all = || [&name, &seen, &part].into_iter().chain(&also);
        // In a row a few words are what somebody wrote, as "Your order", and the first one can still be a button.
        let part_does = if self.row && part.len() > 1 { commands(&part[..1]) } else { commands(&part) };
        let does = part_does || commands(&name) || commands(&seen) || also.iter().any(|it| commands(it));
        if name.is_empty() || does || self.sends || self.more {
            return false;
        }
        let can_be_read = [&self.name, &self.words, &self.part].into_iter().chain(&self.also).all(|it| is_plain(it));
        if self.away && (!can_be_read || all().any(|it| asks(it)) || name.len() < FEW && !shown(&name)) {
            return false;
        }
        if self.to.as_deref().is_some_and(|to| !only_opens(to) || self.away && has_key(to)) {
            return false;
        }
        match &*self.role {
            "field" | "password" => true,
            "tab" | "tree item" => can_be_read,
            // One that opens its list as another thing takes nothing yet.
            "choice" | "list" => self.held || self.opens,
            _ if self.sets() => self.held,
            // It is a link by what it is. Drawn as a button it is one, wherever it leads.
            role if self.to.is_some() && role != "button" => true,
            "pressable" if self.row && name.len() >= LONG => can_be_read,
            _ if self.opens && can_be_read && (name.len() > 1 || shown(&name)) => true,
            _ => known(&name) && (seen.is_empty() || known(&seen)) && also.iter().all(|it| known(it)),
        }
    }

    /// Its press is something that one fills in.
    pub fn sets(&self) -> bool {
        matches!(&*self.role, "checkbox" | "radio" | "option")
    }
}

/// Letters that take no room, so that a word with one of them looks like the word without it.
fn is_unseen(it: char) -> bool {
    matches!(it, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// Whether the rules here can read it. They know words in Latin letters, and a letter that only looks like one of those makes
/// another word of it, as one set letter by letter does.
fn is_plain(name: &str) -> bool {
    let latin = |it: char| matches!(it, '\0'..='\u{24f}' | '\u{1e00}'..='\u{1eff}');
    let single = |it: &[String]| it.iter().all(|it| it.chars().count() == 1 && it.chars().all(char::is_alphabetic));
    name.chars().filter(|it| !is_unseen(*it)).all(|it| latin(it) || !it.is_alphanumeric() && !is_mark(it))
        && !words(name).windows(4).any(single)
}

/// A sign that goes on the letter before it.
fn is_mark(it: char) -> bool {
    matches!(it, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}' | '\u{20d0}'..='\u{20ff}')
}

fn words(name: &str) -> Vec<String> {
    let low: String = name.chars().filter(|it| !is_unseen(*it)).flat_map(char::to_lowercase).collect();
    low.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty()).map(Into::into).collect()
}

fn is(all: &str, word: &str) -> bool {
    all.split_whitespace().any(|it| it == word)
}

/// Delete, pay, buy, send, cancel and unsubscribe, and what else goes further than reading.
const DOES: &str = "delete remove send pay buy publish transfer cancel order unsubscribe post submit reply share confirm accept \
                    approve decline reject purchase checkout donate subscribe invite follow unfollow connect block report \
                    leave archive apply logout logoff verify activate authorize authorise yes allow agree grant deny refuse \
                    save merge retweet repost mute unmute move forward donate rsvp bid";
/// The first of them in German, French, Spanish and Portuguese, Italian, and Dutch.
const ELSEWHERE: &str = "löschen entfernen bezahlen zahlen kaufen bestellen senden absenden abschicken stornieren kündigen \
                         abbestellen abmelden \
                         supprimer effacer payer acheter envoyer annuler résilier désabonner désinscrire \
                         eliminar borrar excluir apagar remover pagar comprar enviar cancelar desuscribir desuscribirse \
                         descadastrar \
                         elimina eliminare cancella cancellare paga pagare acquista acquistare compra invia inviare annulla \
                         annullare disdici disiscriviti \
                         verwijder verwijderen betaal betalen koop kopen verzend verzenden verstuur versturen annuleer \
                         annuleren opzeggen uitschrijven afmelden \
                         ja oui sí sim";

/// To say yes and to say no, in the same.
const CONFIRMS: &str = "bestätigen bestätige genehmigen freigeben aktivieren zustimmen confirmer confirmez approuver valider \
                        activer confirmar confirma aprobar aprovar autorizar activar ativar conferma confermare approva \
                        approvare attiva bevestig bevestigen goedkeuren activeren \
                        akzeptieren akzeptiere annehmen ablehnen erlauben zulassen verweigern anmelden \
                        accepter acceptez accepte refuser refusez refuse autoriser autorisez permettre \
                        aceptar acepta acepto rechazar rechaza permitir \
                        aceitar aceita aceito recusar recusa \
                        accetta accettare accetto rifiuta rifiutare consenti consentire autorizza autorizzare \
                        accepteren accepteer weigeren weiger toestaan";

/// It is told to do what goes further than reading. A long name is somebody's words, where only the first one can tell that.
fn commands(words: &[String]) -> bool {
    let those = if words.len() < LONG { words } else { &words[..1] };
    let two = |a: &str, b: &str| those.windows(2).any(|it| it[0] == a && it[1] == b);
    those.iter().any(|it| is(DOES, it) || is(CONFIRMS, it) || is(ELSEWHERE, it))
        || ["out", "off", "in"].iter().any(|it| two("log", it))
        || two("opt", "out")
        || (two("close", "account") || two("my", "account") && is("close", &those[0]))
}

/// The end of a letter asks for this, in however many words: "Please approve this sign-in now". To open it is to say yes.
fn asks(words: &[String]) -> bool {
    const ASKS: &str = "approve accept confirm verify validate activate authorize authorise allow grant agree decline reject \
                        deny unsubscribe revoke deactivate delete remove cancel pay buy yes";
    let two = |a: &str, b: &str| words.windows(2).any(|it| it[0] == a && it[1] == b);
    // "This was me", "Sign me in".
    two("was", "me")
        || two("wasn", "t")
        || two("not", "me")
        || two("me", "in")
        || two("log", "in")
        || two("sign", "in")
        || words.iter().any(|it| is(ASKS, it) || is(CONFIRMS, it) || is(ELSEWHERE, it))
}

const SHOWS: &str = "search find next previous prev back open close show hide view see more less expand collapse \
                     menu filter filters sort load refresh read";
const WITH: &str = "all the a an of to in by and as page pages result results menu dialog window panel sidebar navigation \
                    list table tab tabs item items message messages talk talks conversation conversations comment comments \
                    notification notifications detail details option options date name newest oldest older newer unread \
                    text it story stories article articles news home";

/// Each word of it is one that only says what is shown.
fn shown(words: &[String]) -> bool {
    words.iter().all(|it| is(SHOWS, it) || is(WITH, it) || it.chars().all(|c| c.is_ascii_digit()))
}

/// Every word of it is one of these, so nothing hides behind it: "Close" is, and "Close issue" is not. Some do something only
/// together: "Close conversation" ends it with a customer, and "Read all" says that all was read.
fn known(words: &[String]) -> bool {
    const PLACES: &str =
        "the a menu dialog window panel sidebar navigation list tab detail details filter filters search";
    let has = |word: &str| words.iter().any(|it| it == word);
    words.iter().any(|it| is(SHOWS, it))
        && shown(words)
        && (!has("close") || words.iter().all(|it| it == "close" || is(PLACES, it)))
        && (!has("read") || has("more"))
}

/// To open an address is free, but for one that says itself that it does something: the link at the end of a letter. Each of its
/// parts is read as a name is, so an article about how to pay is one to read.
pub fn only_opens(address: &str) -> bool {
    const DOES: &str = "delete remove unsubscribe logout logoff signout signoff deactivate disable confirm accept approve decline \
                        reject cancel pay buy purchase send transfer subscribe revoke add verify activate authorize authorise \
                        yes allow agree grant deny refuse rsvp donate optout vote";
    let does = |part: &str| {
        let words = words(&apart(part));
        let those = if words.len() < LONG { &words[..] } else { &words[..1] };
        those.iter().any(|it| is(DOES, it) || is(CONFIRMS, it) || is(ELSEWHERE, it))
            || those.windows(2).any(|it| matches!((&*it[0], &*it[1]), ("log" | "sign" | "opt", "out" | "off")))
    };
    let path = plainly(within(address));
    !path.split(['/', '?', '#', '&', '=', ';']).any(does)
}

/// What stands behind the house in an address.
fn within(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |it| it.1);
    rest.find(['/', '?', '#']).map_or("", |at| &rest[at + 1..])
}

/// Every site reads `%64` as the letter `d`, and one address can stand in another one, written so twice.
fn plainly(address: &str) -> String {
    let mut all = address.as_bytes().to_vec();
    for _ in 0..4 {
        let (mut next, mut at) = (Vec::with_capacity(all.len()), 0);
        while at < all.len() {
            let sign = (all[at] == b'%').then(|| all.get(at + 1..at + 3)).flatten();
            let sign = sign.and_then(|it| std::str::from_utf8(it).ok()).and_then(|it| u8::from_str_radix(it, 16).ok());
            next.push(sign.unwrap_or(all[at]));
            at += if sign.is_some() { 3 } else { 1 };
        }
        if next == all {
            break;
        }
        all = next;
    }
    String::from_utf8_lossy(&all).into_owned()
}

/// `deleteAccount` is two words.
fn apart(part: &str) -> String {
    let mut all = String::with_capacity(part.len());
    let mut low = false;
    for it in part.chars() {
        if low && it.is_uppercase() {
            all.push(' ');
        }
        low = it.is_lowercase();
        all.push(it);
    }
    all
}

/// Something in it looks like a key that was made for this one letter, or it says whose letter it was. Whoever opens such an
/// address has answered. Names of articles are words with a number here and there; a key is letters and digits by turns.
pub fn has_key(address: &str) -> bool {
    let plain = plainly(within(address));
    let mail = |part: &str| part.split_once('@').is_some_and(|it| !it.0.is_empty() && !it.1.is_empty());
    let parts: Vec<&str> = plain.split(['/', '?', '#', '&', '=', ';', ' ']).collect();
    // What a story is called stands in its address. A number beside that is the number of the story.
    let title = |part: &&str| {
        let words = part.split(['-', '_', '.']).filter(|it| it.len() > 1 && it.chars().all(char::is_lowercase));
        words.count() >= FEW
    };
    let called = parts.iter().any(title);
    parts.iter().any(|it| mail(it) || is_split(it))
        || plain.split(|it: char| !it.is_alphanumeric()).any(|it| is_key(it, called))
}

/// A key that was cut into short pieces: `8f-K2-Lq-9Z`.
fn is_split(part: &str) -> bool {
    let all: Vec<&str> = part.split(['-', '_', '.', '~']).filter(|it| !it.is_empty()).collect();
    let mixed = |it: &&&str| {
        let has = |is: fn(char) -> bool| it.chars().any(is);
        has(|c| c.is_ascii_digit()) && has(char::is_alphabetic)
            || has(char::is_lowercase) && it.chars().skip(1).any(char::is_uppercase)
    };
    all.len() >= FEW
        && all.iter().filter(mixed).count() > 1
        && all.iter().map(|it| it.len()).sum::<usize>() <= all.len() * 4
}

fn is_key(piece: &str, called: bool) -> bool {
    let (long, letters) = (piece.chars().count(), piece.chars().any(char::is_alphabetic));
    let digits = piece.chars().any(|it| it.is_ascii_digit());
    let turns = piece.chars().zip(piece.chars().skip(1));
    let turns = turns.filter(|(a, b)| a.is_numeric() != b.is_numeric() || a.is_lowercase() && b.is_uppercase());
    // Nobody can say letters without a vowel, and few write a word in an address in large ones.
    let vowels = piece.chars().filter(|it| !it.is_ascii() || "aeiouy".contains(it.to_ascii_lowercase())).count();
    match turns.count() {
        0 if !letters => long >= if called { 16 } else { 10 },
        0 => long >= 25 || long >= 12 && (vowels * 5 < long || piece.chars().all(char::is_uppercase)),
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
