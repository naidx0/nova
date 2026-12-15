//! Chromium owns text segmentation, including emoji.
use super::desktop::reject;
#[test]
fn no_vendored_emoji_table() {
    reject(&["emoji_regex", "emoji-regex", "isEmoji(", "is_emoji("]);
}
#[test]
fn no_gpui_pre_in_the_engine() {
    let lock = super::desktop::read("Cargo.lock");
    assert!(!lock.contains("gpui-pre"));
}
