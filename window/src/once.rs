//! The kit knows the rows of a list by their names. It takes the row down that went out of sight, and when another one of the
//! same name is still there, that ends the window. So the second one of a name gets a name of its own.

use std::collections::HashSet;

/// The same rows, none of the same name. The first one keeps it.
pub fn once(rows: impl IntoIterator<Item = (u64, u64)>) -> impl Iterator<Item = (u64, u64)> {
    let mut seen = HashSet::new();
    rows.into_iter().map(move |(mut name, stamp)| {
        while !seen.insert(name) {
            name = name.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(1);
        }
        (name, stamp)
    })
}
