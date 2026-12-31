//! Sessions that other programs began come over: `docs/bring.md`.

use crate::{Host, tools::refuse};
use nova_model::{Act, NoCode, Sessions, ThingId};
use nova_store::{Result, Write};

pub const ELSEWHERE: &str = "Open Nova on that computer to bring its sessions over.";

#[derive(Default)]
pub struct Found {}

pub enum Old {}

pub fn only_reads(_: &Write, _: ThingId) -> Result<Option<String>> {
    Ok(None)
}

impl Host {
    pub fn old_sessions(&self) -> Sessions {
        Sessions::default()
    }

    pub fn read_old(&self, _: &Act) -> Result<Old> {
        refuse(NoCode::Missing, "It is not there any more.")
    }
}

pub fn comes(_: &mut Write, _: &Act, old: Old) -> Result<()> {
    match old {}
}
