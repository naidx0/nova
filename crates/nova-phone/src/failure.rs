//! The desk must see a terminal storage error even when it already accepted a press.
pub fn terminal(serial: u64) -> String {
    format!(
        r#"{{"ack":{serial},"paired":false,"pairing":false,"note":"Could not open or save Nova. Reopen the app.","view":{{}}}}"#
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_failed_save_releases_the_pending_command_without_confirming_a_draft() {
        let frame = super::terminal(7);
        assert!(frame.contains(r#""ack":7,"#), "an earlier ack is ignored by PhoneDesk");
        assert!(!frame.contains(r#""draft":"#));
        assert!(frame.contains(r#""note":"Could not"#));
    }
}
