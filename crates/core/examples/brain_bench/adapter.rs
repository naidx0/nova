use sequence_core::{store::Message, Store};

pub fn packet(s: &Store, t: i64, _history: &[Message]) -> String {
    s.failover_packet(t, &[], "library only", "Claude", "partial reply", None)
        .unwrap()
}
pub fn prepare(s: &Store, t: i64) -> bool {
    s.compact_idle(t, 24000, 75).unwrap() && s.cached_history(t, 24000).unwrap().is_some()
}
