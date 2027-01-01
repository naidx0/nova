//! Skills that lie where one agent keeps its own, and how they come to all.
use super::Host;
use nova_model::{No, OwnSkills};
use std::sync::Arc;

impl Host {
    pub(crate) fn own_skills(self: &Arc<Self>, _bring: &[String]) -> Result<OwnSkills, No> {
        Ok(OwnSkills::default())
    }
}
