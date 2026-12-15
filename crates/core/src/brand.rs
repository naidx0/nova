//! The product's name, in one place. The desktop app's window title and the bridge say this constant;
//! the test below checks every place that names the product still says it.

/// What the person reads where the product names itself.
pub const PRODUCT: &str = "Sequence Nova";
/// What the app is called where macOS shows it: the menu bar, the Dock, Finder and the window title.
/// PRODUCT stays in prompts and folder names, so data paths do not move.
pub const APP_NAME: &str = "Nova";

#[cfg(test)]
mod tests {
    use super::{APP_NAME, PRODUCT};
    use std::path::PathBuf;

    fn repo(rel: &str) -> String {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(rel);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    #[test]
    fn every_place_that_names_the_product_says_the_same_name() {
        // The native app went with `native/` (337380e5); the desktop app is the product shell now. Its window title and
        // its start failure say APP_NAME, and the bridge's "already open" reads PRODUCT through this same constant.
        assert!(
            repo("desktop/index.html").contains(&format!("<title>{APP_NAME}</title>")),
            "the window title is APP_NAME"
        );
        assert!(
            repo("desktop/main.cjs").contains(&format!("\"{APP_NAME} could not start\"")),
            "the start failure names APP_NAME"
        );
        assert!(
            repo("crates/seq-bridge/src/boot.rs").contains("sequence_core::brand::PRODUCT"),
            "the bridge names the product through PRODUCT"
        );
        assert_eq!(APP_NAME, "Nova");
        // Negative control: an old name is not what the files say.
        assert_ne!(PRODUCT, "Sequence");
        assert!(!repo("desktop/index.html").contains("<title>Sequence"));
    }

    #[test]
    fn the_gate_hook_says_who_wrote_it_with_the_product_name() {
        let s = crate::gatehook::hook_script("push");
        assert!(s.contains(&format!("# Written by {PRODUCT}.")), "{s}");
        assert!(!s.contains("Sequence Next"));
    }
}
