// One integration binary for the tests that do not mutate process-wide state.

#[path = "accounts.rs"]
mod accounts;

#[path = "adoption.rs"]
mod adoption;

#[path = "brought.rs"]
mod brought;

#[path = "by_provider.rs"]
mod by_provider;

#[path = "detected.rs"]
mod detected;

#[path = "gemini_home.rs"]
mod gemini_home;

#[path = "google_auth.rs"]
mod google_auth;

#[path = "mcp_auth.rs"]
mod mcp_auth;

#[path = "oauth.rs"]
mod oauth;

#[path = "open_race.rs"]
mod open_race;

#[path = "pool.rs"]
mod pool;

#[path = "resolve.rs"]
mod resolve;

#[path = "rev1232_google.rs"]
mod rev1232_google;

#[path = "status_reaped.rs"]
mod status_reaped;
