//! Names of well-known sites, so that nobody has to know whether one ends in `.com` or `.so`.

use nova_desk::services;

use super::hits::{Hit, Is};

/// Beside the services that Nova connects to.
const MORE: &[(&str, &str)] = &[
    ("Amazon", "amazon.com"),
    ("Bitbucket", "bitbucket.org"),
    ("ChatGPT", "chatgpt.com"),
    ("Discord", "discord.com"),
    ("Dropbox", "dropbox.com"),
    ("eBay", "ebay.com"),
    ("Etsy", "etsy.com"),
    ("Facebook", "facebook.com"),
    ("GitLab", "gitlab.com"),
    ("Google", "google.com"),
    ("Google Docs", "docs.google.com"),
    ("Google Drive", "drive.google.com"),
    ("Google Maps", "maps.google.com"),
    ("Hacker News", "news.ycombinator.com"),
    ("iCloud", "icloud.com"),
    ("Instagram", "instagram.com"),
    ("LinkedIn", "linkedin.com"),
    ("Medium", "medium.com"),
    ("Netflix", "netflix.com"),
    ("Outlook", "outlook.com"),
    ("Pinterest", "pinterest.com"),
    ("Reddit", "reddit.com"),
    ("Shopify", "shopify.com"),
    ("Spotify", "open.spotify.com"),
    ("Stack Overflow", "stackoverflow.com"),
    ("TikTok", "tiktok.com"),
    ("Trello", "trello.com"),
    ("Twitch", "twitch.tv"),
    ("Twitter", "x.com"),
    ("WhatsApp", "web.whatsapp.com"),
    ("Wikipedia", "wikipedia.org"),
    ("X", "x.com"),
    ("YouTube", "youtube.com"),
    ("Zoom", "zoom.us"),
];

/// What people call the site of this address, where that is known.
pub fn called(site: &str) -> Option<&'static str> {
    // One that has two names goes by the newer one.
    let more = MORE.iter().rfind(|it| it.1 == site).map(|it| it.0);
    more.or_else(|| services::all().find(|it| it.site() == site).map(|it| it.name))
}

/// Who types one of these can as well look for the word, or ask an agent about it.
const WORDS: &[&str] =
    &["box", "intercom", "linear", "medium", "monday", "neon", "notion", "sentry", "square", "stripe", "x", "zoom"];

/// The site with this very name.
pub fn site(typed: &str) -> Option<Hit> {
    let typed = typed.trim();
    let is = |name: &str| !typed.is_empty() && name.to_lowercase() == typed.to_lowercase();
    let more = MORE.iter().find(|it| is(it.0)).copied();
    let (name, at) = more.or_else(|| {
        let it = services::all().find(|it| is(it.name) && !it.site().ends_with(".invalid"))?;
        Some((it.name, it.site()))
    })?;
    Some(Hit { is: Is::Named, address: format!("https://{at}/"), name: name.into() })
}

pub fn is_word(typed: &str) -> bool {
    WORDS.contains(&&*typed.trim().to_lowercase())
}

#[test]
fn each_name_leads_to_one_site_and_each_word_is_a_name() {
    for (name, at) in MORE {
        let hit = site(&name.to_uppercase()).unwrap();
        assert_eq!((&*hit.name, hit.address), (*name, format!("https://{at}/")));
        assert!(nova_desk::words::address(at).is_some(), "{at}");
    }
    for word in WORDS {
        assert!(site(word).is_some(), "{word}");
    }
    assert_eq!([site(""), site("you"), site("youtube cats")], [None, None, None]);
}
