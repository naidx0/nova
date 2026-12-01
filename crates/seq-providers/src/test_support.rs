//! Test support: open provider sessions on an isolated, uncapped slot limiter rather than the machine-wide one.
use crate::{Session, SessionSpec};
use sequence_core::agent_slots::AgentSlots;
use std::sync::Arc;

/// Give `spec` one slot of its own uncapped limiter. The limiter lives as long as the slot in `spec.keepalive`.
pub fn isolated(mut spec: SessionSpec) -> SessionSpec {
    let slots = AgentSlots::new(usize::MAX);
    spec.keepalive.push(Arc::new(
        slots
            .try_acquire(sequence_core::threadtools::MAX_DEPTH as u32)
            .expect("an isolated limiter slot"),
    ));
    spec
}

/// Open `spec` on its own uncapped limiter.
pub async fn open_isolated(spec: SessionSpec) -> Result<Box<dyn Session>, String> {
    crate::open(isolated(spec)).await.map_err(|e| e.to_string())
}
