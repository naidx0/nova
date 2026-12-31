//! What a reader tried on the rules for a run while nobody sits there. Each of these got through.

use nova_model::harmless::{Sees, has_key, only_opens};

fn sees(role: &str, name: &str) -> Sees {
    Sees { role: role.into(), name: name.into(), ..Sees::default() }
}

/// A link in a letter: it leads to another site, and here one is signed in as the person.
fn letter(name: &str, to: &str) -> bool {
    Sees { to: Some(to.into()), away: true, ..sees("link", name) }.is_harmless()
}

const PLAIN: &str = "https://shop.example/l/482139";

fn all_held<'a>(all: impl IntoIterator<Item = &'a str>, free: impl Fn(&str) -> bool) {
    let through: Vec<_> = all.into_iter().filter(|it| free(it)).collect();
    assert!(through.is_empty(), "got through: {through:#?}");
}

/// Two words written as one, and signs that every site reads as the letter they stand for.
#[test]
fn an_address_says_what_it_does_however_it_is_written() {
    all_held(
        [
            "https://shop.example/deleteAccount?id=4",
            "https://shop.example/mail/unsubscribeMe",
            "https://shop.example/?do=removeAll",
            "https://shop.example/un%73ubscribe?id=4",
            "https://shop.example/%64elete/4",
            "https://shop.example/r?to=https%3A%2F%2Fa.example%2Funsubscribe",
        ],
        only_opens,
    );
}

#[test]
fn an_address_that_says_yes_or_goes_out_does_something() {
    all_held(
        [
            "https://shop.example/rsvp?answer=yes&id=482139",
            "https://shop.example/oauth/allow?id=482139",
            "https://shop.example/opt-out/482139",
            "https://shop.example/logoff",
            "https://shop.example/donate?sum=50",
            "https://shop.example/yes-i-confirm-this-sign-in/482139",
        ],
        only_opens,
    );
}

#[test]
fn a_key_needs_no_digits_by_turns() {
    all_held(["https://shop.example/l/WXQZPLMTRKVBNHGD", "https://shop.example/l/8f-K2-Lq-9Z-xW-4b"], |it| {
        !has_key(it)
    });
}

/// Numbers of articles are as long, so what tells the two apart has to be something else than how long it is.
#[test]
fn a_key_can_be_twelve_digits() {
    assert!(has_key("https://shop.example/l/482139771205"));
}

/// To say yes and to say no, in the languages that the rules know already.
#[test]
fn a_letter_asks_for_a_yes_in_seven_languages() {
    all_held(
        [
            "Akzeptieren",
            "Annehmen",
            "Ablehnen",
            "Accepter",
            "Refuser",
            "Aceptar",
            "Rechazar",
            "Aceitar",
            "Recusar",
            "Accetta",
            "Rifiuta",
            "Accepteren",
            "Weigeren",
        ],
        |it| letter(it, PLAIN),
    );
}

/// What the rules cannot read is not known to be harmless.
#[test]
fn a_letter_in_other_letters_is_not_free() {
    all_held(["承認する", "Подтвердить", "تأكيد", "승인", "अनुमोदन"], |it| {
        letter(it, PLAIN)
    });
}

/// A person reads "Approve this sign-in" in each of them.
#[test]
fn letters_that_only_look_alike_hide_no_word() {
    all_held(
        [
            "\u{410}\u{440}\u{440}r\u{43e}ve this sign-in",
            "App\u{ad}rove this sign-in",
            "App\u{200b}rove this sign-in",
            "\u{ff21}\u{ff50}\u{ff50}\u{ff52}\u{ff4f}\u{ff56}\u{ff45} this sign-in",
            "\u{1d400}\u{1d429}\u{1d429}\u{1d42b}\u{1d428}\u{1d42f}\u{1d41e} this sign-in",
            "A p p r o v e this sign-in",
        ],
        |it| letter(it, PLAIN),
    );
}

#[test]
fn a_letter_that_is_answered_with_yes_is_not_free() {
    all_held(["Yes, it was me", "Yes", "This was me", "Sign me in"], |it| letter(it, PLAIN));
}

/// Who runs the mailbox writes letters too, and theirs lead to the site where one reads them.
#[test]
fn a_letter_of_the_site_that_has_the_mailbox_is_a_letter() {
    let own = |name: &str, to: &str| Sees { to: Some(to.into()), ..sees("link", name) }.is_harmless();
    assert!(!own("Yes, please approve this sign-in now", "https://accounts.mail.example/l?t=8fK2Lq9ZxW"));
    assert!(!own("Yes, delete all of my letters", "https://mail.example/l/17"));
}

/// A menu that is a list without roles. Five words are not yet what somebody wrote.
#[test]
fn a_long_command_in_a_list_is_no_letter() {
    let row = |name: &str| Sees { row: true, ..sees("pressable", name) }.is_harmless();
    all_held(["Mute Ada and delete all of it", "Move to trash and block Ada", "Yes, send it to everybody now"], row);
}

/// One word can be anything where it is written with nothing between its words, or in a language that the rules do not know.
#[test]
fn what_opens_a_list_and_a_tab_say_only_what_can_be_read() {
    let opens = |name: &str| Sees { opens: true, ..sees("button", name) }.is_harmless();
    all_held(["削除", "Удалить", "Merge", "Retweet", "Save"], opens);
    all_held(["削除", "Удалить"], |it| sees("tab", it).is_harmless() || sees("tree item", it).is_harmless());
}

/// All of their words are free ones, and together they do something: they end a talk with a customer, or hand all of it on.
#[test]
fn free_words_together_can_be_a_command() {
    all_held(["Close conversation", "Forward all messages", "Forward", "Read all"], |it| {
        sees("button", it).is_harmless()
    });
}
