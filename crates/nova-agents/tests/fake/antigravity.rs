//! Antigravity speaks the Agent Client Protocol with a few words of its own.

#[path = "acp.rs"]
mod acp;

fn main() {
    acp::known("antigravity");
}
