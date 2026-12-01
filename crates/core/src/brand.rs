//! The product's name, in one place (owner, wave 5). The native app and the window titles read this constant;
//! the test below checks every place that names the product still says it.

/// What the person reads where the product names itself.
pub const PRODUCT: &str = "Sequence Nova";
/// What the app is called where macOS shows it: the menu bar, the Dock, Finder and the window title (Max, Nov 21 2026).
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
        // The old shell's brand files went with it (issue #230); the native app is the product
        // shell now. Its window title reads PRODUCT through this same constant.
        let main = repo("native/app/src/main.rs");
        assert!(
            main.contains("brand::APP_NAME"),
            "window title must read APP_NAME"
        );
        assert!(
            repo("native/app/src/mac.rs").contains("brand::APP_NAME"),
            "the app menu must read APP_NAME"
        );
        assert!(
            repo("native/tools/bundle_macos.py").contains(&format!("NAME = \"{APP_NAME}\"")),
            "the bundle's CFBundleName is APP_NAME"
        );
        assert_eq!(APP_NAME, "Nova");
        assert!(main.contains("the native Sequence Nova app"));
        // Negative control: an old name is not what the files say.
        assert_ne!(PRODUCT, "Sequence");
    }

    #[test]
    fn the_gate_hook_says_who_wrote_it_with_the_product_name() {
        let s = crate::gatehook::hook_script("push");
        assert!(s.contains(&format!("# Written by {PRODUCT}.")), "{s}");
        assert!(!s.contains("Sequence Next"));
    }
}
