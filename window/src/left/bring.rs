//! Sessions that other programs began on this computer, and how a person brings them over.

#[derive(Default)]
pub struct Bring {
    report: Option<()>,
}

#[cfg(test)]
#[path = "bring_tests.rs"]
mod tests;
