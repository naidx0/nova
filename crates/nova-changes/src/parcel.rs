//! A folder in one file, for another computer of the person.

use crate::{
    Shelf,
    git::{Result, no},
};
use nova_model::{NoCode, afar::Packed};
use std::path::Path;

/// What a folder weighs that is to go, before anything is made of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Weighs {
    pub bytes: u64,
    pub stays: Vec<String>,
}

impl Shelf {
    pub fn weighs(&self, _folder: &Path, _has: Option<&str>, _most: u64) -> Result<Weighs> {
        no(NoCode::Failed, "Nothing goes yet.")
    }

    pub fn packs(&self, _folder: &Path, _has: Option<&str>, _most: u64, _into: &Path) -> Result<Packed> {
        no(NoCode::Failed, "Nothing goes yet.")
    }

    pub fn unpacks(&self, _from: &Path, _it: &Packed, _known: Option<&Path>, _to: &Path) -> Result<Vec<String>> {
        no(NoCode::Failed, "Nothing goes yet.")
    }

    pub fn lays_in(&self, _from: &Path, _it: &Packed, _project: &Path) -> Result<bool> {
        no(NoCode::Failed, "Nothing goes yet.")
    }
}
