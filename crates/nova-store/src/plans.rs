//! What is to be done in a thread, step by step.

use crate::{Result, Write};
use nova_model::{Gone, PlanId, Row, ThingId, plans::Plan};

impl Write<'_> {
    pub fn plans(&self) -> Result<Vec<Plan>> {
        self.all()
    }

    pub fn plan(&self, id: PlanId) -> Result<Option<Plan>> {
        self.one(id.0)
    }

    /// Windows only hear of what is different.
    pub fn put_plan(&mut self, mut it: Plan) -> Result<()> {
        if let Some(before) = self.plan(it.id)? {
            it.rev = before.rev;
            if before == it {
                return Ok(());
            }
        }
        it.rev = self.news.rev;
        self.put(it.id.0, Row::Plan(it))
    }

    /// With the thread that had it.
    pub fn delete_plan(&mut self, of: ThingId) -> Result<()> {
        let id = PlanId::of(of);
        if self.plan(id)?.is_none() { Ok(()) } else { self.put(id.0, Row::Gone(Gone::Plan(id))) }
    }
}
