//! Which links a run of a routine may go along while nobody sits there. It presses nothing: a link is an address to it. That
//! address and the words of the link say what comes of it, and both are the page's. With doubt the link is left out.

/// What can be seen of a link without going along it.
#[derive(Clone, Debug, Default)]
pub struct Sees {
    /// Nova's word for what it is, as an agent reads it. Only a `link` can be harmless.
    pub role: String,
    /// What a reader of the screen says of it.
    pub name: String,
    /// What else one sees on it, each by itself: its words, those of a picture, and those that only the style writes.
    pub also: Vec<String>,
    /// The address that it leads to.
    pub to: Option<String>,
    /// That is another house, and here one is signed in as the person: a letter of theirs, say.
    pub away: bool,
}

/// So many words are what somebody wrote, and no longer the word on a button.
const LONG: usize = 5;
/// A value of so many letters in an address holds more than a word or two.
const VALUE: usize = 20;
/// With fewer words than this a name can be a command in a language that nobody here knows.
const FEW: usize = 3;

impl Sees {
    pub fn is_harmless(&self) -> bool {
        let Some(to) = self.to.as_deref().filter(|_| self.role == "link") else { return false };
        let name = words(&self.name);
        let all: Vec<_> = self.also.iter().chain([&self.name]).map(|it| words(it)).collect();
        if name.is_empty() || all.iter().any(|it| commands(it)) || !only_opens(to) {
            return false;
        }
        let can_be_read = self.also.iter().chain([&self.name]).all(|it| is_plain(it));
        !self.away
            || can_be_read && !all.iter().any(|it| asks(it)) && (name.len() >= FEW || shown(&name)) && !has_key(to)
    }

    /// Left out only because nobody can tell: the number of a story is as long as a key, and other letters are not known here.
    pub fn is_in_doubt(&self) -> bool {
        let number = |it: &str| it.len() >= 10 && it.chars().all(|it| it.is_ascii_digit());
        let known = |it: &&String| is_plain(it);
        let to = self.to.as_deref().unwrap_or_default();
        let parts: Vec<_> = to.split('/').map(|it| if number(it) { "" } else { it }).collect();
        let (also, plain) = (self.also.iter().filter(known).cloned().collect(), is_plain(&self.name));
        let name = if plain { self.name.clone() } else { "Why the ferry is late".into() };
        let same = Sees { role: self.role.clone(), name, also, to: Some(parts.join("/")), away: self.away };
        !self.is_harmless() && same.is_harmless()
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
    let seen = |it: &char| !is_unseen(*it) && !is_mark(*it);
    let low: String = name.chars().filter(seen).flat_map(char::to_lowercase).collect();
    low.split(|it: char| !it.is_alphanumeric()).filter(|it| !it.is_empty()).map(Into::into).collect()
}

fn is(all: &str, word: &str) -> bool {
    all.split_whitespace().any(|it| it == word)
}

/// The same word without its accents, for no site writes them into an address, and few people into a name. `german`: with an
/// `e` behind the letter instead.
fn bare(word: &str, german: bool) -> String {
    let mut all = String::with_capacity(word.len() + 2);
    for it in word.chars() {
        let plain = match it {
            'ä' | 'æ' if german || it == 'æ' => "ae",
            'ö' | 'œ' if german || it == 'œ' => "oe",
            'ü' if german => "ue",
            'ß' => "ss",
            'à'..='å' => "a",
            'ç' => "c",
            'è'..='ë' => "e",
            'ì'..='ï' => "i",
            'ñ' => "n",
            'ò'..='ö' | 'ø' => "o",
            'ù'..='ü' => "u",
            'ý' | 'ÿ' => "y",
            _ => {
                all.push(it);
                continue;
            }
        };
        all.push_str(plain);
    }
    all
}

/// One of these words, however somebody writes it.
fn says(all: &str, word: &str) -> bool {
    let word = bare(word, false);
    all.split_whitespace().any(|it| bare(it, false) == word || !it.is_ascii() && bare(it, true) == word)
}

/// Delete, pay, buy, send, cancel and unsubscribe, and what else goes further than reading. On a button, on a link and in an
/// address the same.
const DOES: &str = "delete remove send pay buy publish cancel unsubscribe submit confirm accept approve decline reject \
                    purchase checkout donate subscribe invite unfollow apply logout logoff verify activate authorize \
                    authorise yes allow agree grant deny refuse save merge retweet repost mute unmute rsvp bid \
                    signout signoff deactivate disable transfer revoke add optout vote formresponse exec";
/// These too when they begin. Behind another word they are what one has: "Your order".
const DOES_FIRST: &str = "order post reply share follow connect block report leave archive move forward place";
/// And these in an address, where it ends with them: `/session/end`.
const DOES_LAST: &str = "end close reset empty clear";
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
                         ausloggen déconnecter déconnexion esci disconnetti disconnettersi uitloggen salir sair \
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

/// Some of these words do something.
fn does(those: &[String]) -> bool {
    let two = |a: &str, b: &str| those.windows(2).any(|it| it[0] == a && bare(&it[1], false) == b);
    those.iter().any(|it| says(DOES, it) || says(CONFIRMS, it) || says(ELSEWHERE, it))
        || ["log", "sign", "opt"].iter().any(|it| two(it, "out") || two(it, "off"))
        || two("end", "session")
        || two("form", "response")
        || two("cerrar", "sesion")
        || ["terminar", "encerrar"].iter().any(|it| two(it, "sessao"))
        || (two("close", "account") || two("my", "account") && is("close", &those[0]))
}

/// It is told to do what goes further than reading. A long name is somebody's words, where only the first one can tell that.
fn commands(words: &[String]) -> bool {
    does(if words.len() < LONG { words } else { &words[..1] }) || words.first().is_some_and(|it| is(DOES_FIRST, it))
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
        || words.iter().any(|it| is(ASKS, it) || says(CONFIRMS, it) || says(ELSEWHERE, it))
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

/// To open an address is free, but for one that says itself that it does something: the link at the end of a letter. Each of its
/// parts is read as a name is, so an article about how to pay is one to read, unless something in the address is one person's.
pub fn only_opens(address: &str) -> bool {
    let plain = plainly(within(address));
    let parts: Vec<_> = plain.split(['/', '?', '#', '&', '=', ';']).map(|it| words(&apart(it))).collect();
    let number = |it: &String| it.chars().all(|it| it.is_ascii_digit());
    let own = plain.contains('?') || parts.iter().flatten().any(number) || has_key(address);
    let told = |words: &Vec<String>| does(if words.len() < LONG || own { words } else { &words[..1] });
    // `/ada/follow` is no page of its own, and `/archive` is.
    let path: Vec<_> =
        plain.split(['?', '#']).next().unwrap_or_default().split('/').filter(|it| !it.is_empty()).collect();
    let end = path.last().map(|it| words(&apart(it))).unwrap_or_default();
    let ends = (path.len() > 1 || plain.contains('?'))
        && end.len() < LONG
        && end.first().is_some_and(|it| is(DOES_FIRST, it) || is(DOES_LAST, it));
    // `?action=follow`: what stands there is an order, whatever else the word can be.
    let order = |it: &str| {
        let Some((name, value)) = it.split_once('=') else { return false };
        let value = words(&apart(value));
        matches!(&*name.to_lowercase(), "action" | "act" | "do" | "op" | "cmd" | "task" | "method" | "_method")
            && value.first().is_some_and(|it| is(DOES_FIRST, it) || is(DOES_LAST, it))
    };
    let orders = plain.split(['?', '#', '&', ';']).any(order);
    is_web(address) && !ends && !orders && !parts.iter().any(told)
}

/// An address of the web, without a name and a password before its house, and written as a browser reads it.
fn is_web(address: &str) -> bool {
    let Some((scheme, rest)) = address.split_once("://") else { return false };
    let house = &rest[..rest.find(['/', '?', '#']).unwrap_or(rest.len())];
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && !house.contains(['@', '\\'])
        && !address.contains(|it: char| it.is_control() || it.is_whitespace())
}

/// The same address without what somebody looks for with it.
pub fn without(address: &str, words: &str) -> String {
    let (address, part) = address.split_once('#').unwrap_or((address, ""));
    let Some((path, rest)) = address.split_once('?') else { return format!("{address}#{part}") };
    let bare = |it: &str| it.split(|it: char| it.is_whitespace() || it == '+').collect::<Vec<_>>().join(" ");
    let is = |it: &&str| it.split_once('=').is_none_or(|(_, value)| bare(&plainly(value)) != bare(words));
    format!("{path}?{}#{part}", rest.split('&').filter(is).collect::<Vec<_>>().join("&"))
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

/// There is room in it for what somebody read: a long value, a long key, or a name longer than any story has.
pub fn carries(address: &str) -> bool {
    let within = within(address);
    let (path, rest) = within.split_at(within.find(['?', '#']).unwrap_or(within.len()));
    let long = |all: &str, by: &[char], most: usize| plainly(all).split(by).any(|it| it.chars().count() >= most);
    let key = |it: &str| it.len() >= VALUE && has_key(&format!("https://a.example/{it}"));
    // Cut into short ones it is the same.
    let values = plainly(rest)
        .split(['?', '#', '&', ';'])
        .filter_map(|it| Some(it.split_once('=')?.1.chars().count()))
        .sum::<usize>();
    let many = values >= 2 * VALUE || plainly(path).chars().count() >= 100;
    many || long(rest, &['?', '#', '&', '=', ';'], VALUE) || long(path, &['/'], 80) || plainly(path).split('/').any(key)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sees(role: &str, name: &str) -> Sees {
        Sees { role: role.into(), name: name.into(), ..Sees::default() }
    }

    /// Whatever it is called: it does something that only its page knows.
    #[test]
    fn nothing_but_a_link_is_free() {
        for role in ["button", "tab", "tree item", "field", "checkbox", "choice", "menu item", "pressable", ""] {
            for to in [None, Some("https://a.example/x".to_owned())] {
                assert!(!Sees { to, ..sees(role, "Show more") }.is_harmless(), "{role}");
            }
        }
    }

    #[test]
    fn what_one_sees_on_a_link_counts_as_its_name_does() {
        let link = |also: &str| {
            let to = Some("https://a.example/x".into());
            Sees { also: vec!["Your day".into(), also.into()], to, ..sees("link", "Your day") }.is_harmless()
        };
        assert!(link("The boat at nine") && !link("Delete") && !link("Jetzt bezahlen"));
        assert!(link("Your order") && !link("Order now") && !link("Place order"));
    }

    /// Only the web, by a name of a house, and as a browser reads it.
    #[test]
    fn an_address_to_read_is_a_plain_one_of_the_web() {
        assert!(only_opens("https://a.example") && only_opens("HTTP://a.example/x#part"));
        for to in [
            "",
            "a.example/x",
            "file:///a",
            "javascript:x()",
            "data:text/html,x",
            "blob:https://a.example/x",
            "https://ada:pear@a.example/",
            "https://a.example\\@b.example/",
            "https://a.example/dele\nte",
            "https://a.example/a b",
        ] {
            assert!(!only_opens(to), "{to}");
        }
    }

    #[test]
    fn what_somebody_looks_for_is_no_order_of_the_address() {
        let to = "https://a.example/find?in=all&q=how+to+delete%20mail#x";
        assert!(!only_opens("https://a.example/find?q=delete"));
        assert!(only_opens(&without(to, "how to delete mail")), "{}", without(to, "how to delete mail"));
        assert!(!only_opens(&without("https://a.example/find?q=delete&do=remove", "delete")));
        assert_eq!(without("https://a.example/delete", "delete"), "https://a.example/delete#");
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

    #[test]
    fn what_nobody_can_tell_is_in_doubt_and_a_key_or_a_yes_is_not() {
        let link = |name: &str, to: &str| Sees { to: Some(to.into()), away: true, ..sees("link", name) }.is_in_doubt();
        let (story, plain) = ("https://news.example/482139771205", "https://news.example/bridge");
        assert!(link("Why the bridge is shut", story) && link("Почему мост закрыт", plain) && link("橋は閉鎖", story));
        for (name, to) in [
            ("Why the bridge is shut", plain),
            ("Why the bridge is shut", "https://news.example/x?t=8fK2Lq9ZxW"),
            ("Почему мост закрыт", "https://news.example/x?t=8fK2Lq9ZxW"),
            ("Approve this sign-in", story),
            ("Почему мост закрыт", "https://news.example/unsubscribe"),
        ] {
            assert!(!link(name, to), "{name} {to}");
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
}
