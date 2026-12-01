//! What the activity feed still gives the app (docs/sidebar-clean-plan.md slice 4, owner Nov 20 2026: "getting rid of
//! activity"): the Activity page and its sidebar row are gone. Its approvals are Home's Needs you, and a mention lights
//! the row of the chat it happened in until that chat is opened (`thread_mark_seen`).

/// The most rows asked of the feed.
pub const LIMIT: usize = 200;

/// Unread mentions per thread on the person's data: the light on each chat's row.
pub fn mentions_by_thread(api: &nova_data::Api) -> std::collections::HashMap<i64, u32> {
    api.unread_mentions_by_thread().unwrap_or_default()
}
