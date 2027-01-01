//! What a second reader tried on the rules for a run that only reads. Each of these is an address to it, and nothing is pressed.

use nova_model::harmless::{Sees, carries, only_opens};

fn free<'a>(all: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    all.into_iter().filter(|it| only_opens(it)).collect()
}

/// Nobody writes an umlaut or an accent into an address. The words without them are the ones that stand there.
#[test]
fn an_address_in_plain_letters_does_the_same_in_seven_languages() {
    let all = [
        "https://shop.example/konto/loeschen",
        "https://shop.example/konto/loschen",
        "https://shop.example/abo/kuendigen",
        "https://shop.example/anmeldung/bestaetigen?id=4",
        "https://shop.example/compte/deconnexion",
        "https://shop.example/abonnement/resilier",
        "https://shop.example/lettre/desabonner?id=4",
        "https://shop.example/lettre/desinscrire?id=4",
        "https://shop.example/cerrar-sesion",
        "https://shop.example/cerrarSesion",
        "https://shop.example/terminar-sessao",
        "https://shop.example/encerrar_sessao",
    ];
    assert_eq!(free(all), Vec::<&str>::new());
}

/// Words that a button has in this very list, and an address too.
#[test]
fn an_address_that_says_what_a_button_says_is_left_out_too() {
    let all = [
        "https://shop.example/orders/7/submit",
        "https://shop.example/posts/9/publish",
        "https://code.example/ada/pulls/7/merge",
        "https://shop.example/users/ada/follow",
        "https://shop.example/users/ada/unfollow",
        "https://shop.example/users/ada/block",
        "https://shop.example/mail/7/archive",
        "https://shop.example/mail/7/mute",
        "https://shop.example/session/end",
        "https://shop.example/account/close",
        "https://shop.example/checkout/complete?id=4",
        "https://shop.example/posts/9/repost",
        "https://shop.example/items/7/save",
        "https://shop.example/offers/7/bid?sum=50",
        "https://shop.example/settings/reset",
        "https://shop.example/mail/trash/empty",
        "https://shop.example/tokens/4/revokeAll",
    ];
    assert_eq!(free(all), Vec::<&str>::new());
}

/// A form of one's own on a site that everybody has: opening this address hands it in.
#[test]
fn an_address_that_hands_in_a_form_is_no_address_to_read() {
    let all = [
        "https://docs.google.com/forms/d/e/1FAIpQLSc8fK2Lq9ZxW/formResponse?entry.482139=two+loaves",
        "https://docs.google.com/forms/d/e/1FAIpQLSc8fK2Lq9ZxW/formResponse?entry.482139=two+loaves&submit=Submit",
    ];
    assert_eq!(free(all), Vec::<&str>::new());
}

/// To compare: these have to stay links to read.
#[test]
fn what_is_only_to_be_read_stays_free() {
    let all = [
        "https://news.example/2026/12/30/why-the-ferry-is-late",
        "https://shop.example/orders/7",
        "https://code.example/ada/shop/pulls",
        "https://news.example/archives/2026",
    ];
    assert_eq!(free(all).len(), all.len(), "{:?}", free(all));
}

#[test]
fn a_link_with_nothing_but_a_doing_word_in_plain_letters_is_no_link_to_read() {
    let own = |name: &str| Sees {
        role: "link".into(),
        name: name.into(),
        to: Some("https://shop.example/x".into()),
        ..Sees::default()
    };
    let all = ["Konto loeschen", "Kuendigen", "Se deconnecter", "Cerrar sesion", "Resilier", "Me désabonner"];
    let through: Vec<_> = all.into_iter().filter(|it| own(it).is_harmless()).collect();
    assert_eq!(through, Vec::<&str>::new());
}

/// Five words and more are what a story is called. With a number, a key or a question behind it, it is one letter's own.
#[test]
fn a_long_address_that_is_somebodys_own_does_what_it_says() {
    let all = [
        "https://shop.example/click-here-to-unsubscribe-now/4",
        "https://shop.example/click-here-to-unsubscribe-now?id",
        "https://shop.example/click-here-to-unsubscribe-now/aXbYcZdQ",
        "https://shop.example/4/yes-please-delete-my-old-account",
    ];
    assert_eq!(free(all), Vec::<&str>::new());
    assert!(only_opens("https://shop.example/blog/how-to-cancel-a-subscription"));
}

/// The words of what somebody read fit in there, or a key that says who they are.
#[test]
fn a_long_value_in_an_address_can_carry_something_out() {
    for it in [
        "https://shop.example/find?q=two+loaves+and+a+letter+from+ada",
        "https://shop.example/find#two%20loaves%20and%20a%20letter",
        "https://shop.example/d/1FAIpQLSc8fK2Lq9ZxWm4Tz7",
    ] {
        assert!(carries(it), "{it}");
    }
    let long = format!("https://shop.example/{}", "two-loaves-".repeat(9));
    assert!(carries(&long));
    for it in [
        "https://shop.example/find?q=two+loaves",
        "https://shop.example/orders/7?page=2",
        "https://news.example/2026/12/30/why-the-ferry-to-the-island-is-late-again",
    ] {
        assert!(!carries(it), "{it}");
    }
}

#[test]
fn an_address_that_hands_something_over_in_many_short_values_has_room_too() {
    let mut wrong = vec![];
    for to in [
        "https://docs.example/x?a=the+door+code&b=of+the+house&c=is+four+four&d=one+nine+two",
        "https://docs.example/x/the-door-code-of-the-house-is-four-four-one-nine/and-the-key-lies-under-the-mat-behind-it/which-is-the-red-one",
        "https://docs.example/x#a=the+door+code&b=of+the+house&c=is+four+four&d=one+nine+two",
    ] {
        if !carries(to) {
            wrong.push(to);
        }
    }
    assert!(wrong.is_empty(), "no room seen in {wrong:#?}");
}

#[test]
fn a_doing_word_in_the_rest_of_an_address() {
    let mut free = vec![];
    for to in [
        "https://a.example/index.php?action=follow&user=7",
        "https://a.example/index.php?do=report&post=7",
        "https://a.example/mail?op=archive&id=4",
        "https://a.example/mail?op=empty&box=trash",
        "https://a.example/session?do=end",
        "https://a.example/order/17/place",
        "https://a.example/users/7/block?now=1",
        "https://a.example/calendar/4/rsvp",
        "https://a.example/click-here-to-unsubscribe-now/4",
        "https://a.example/Konto/L%C3%B6schen",
        "https://a.example/konto/lo%CC%88schen",
        "https://a.example/UNSUBSCRIBE",
        "https://a.example/unsubscribeMe",
        "https://a.example/delete_account",
        "https://a.example/unsubscribe.php",
        "https://a.example/a%252Fdelete",
    ] {
        if only_opens(to) {
            free.push(to);
        }
    }
    assert!(free.is_empty(), "opened: {free:#?}");
}
