//! Nova signs in for the person. Not built yet.

use super::Pages;
use crate::{PageId, SignedIn, Stop};

impl Pages {
    /// Signs in with what is kept for this name at the very address where the page is, once.
    pub fn sign_in(&self, _: PageId, _: &str, done: impl FnOnce(Result<SignedIn, Stop>) + 'static) {
        done(Err(Stop::NoForm));
    }
}
