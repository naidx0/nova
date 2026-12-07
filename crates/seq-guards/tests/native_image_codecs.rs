//! Ticket 276: the app decodes PNG and JPEG (ticket 1059: the Files pane; it asks for `jpeg` itself on the
//! workspace `image` dependency in native/Cargo.toml), but gpui-pre's manifest enables every `image` codec and
//! resvg's `raster-images` (about 0.8 MiB of codecs: jpeg, webp, exr, tiff, gif, qoi). The vendored
//! `native/vendor/gpui-pre`, `gpui-pre-windows`, `gpui-pre-apple` and `gpui-pre-macos` manifests must keep the codec set
//! trimmed; gpui-pre's own source still names the gif and webp decoder types, and the clipboard's
//! DIB path needs bmp, which only the Windows tables may carry (Nov 21 2026).
use std::path::{Path, PathBuf};

// Nov 21 2026: `bmp` is Windows-only (the clipboard's CF_DIB read lives in gpui-pre-windows), so the
// Windows tables must keep it and the shared and macOS tables must not carry it: its decoder tables
// cost the macOS binary a slice of the 17 MiB cap for a path that can never run there.
const KEPT_IMAGE_FEATURES: [&str; 2] = ["png", "rayon"];
// Dec 7 2026: gif and webp are decoded by macOS ImageIO there (vendor/gpui-pre src/system_image.rs), so only
// tables that reach Windows carry the `image` decoders: about 0.28 MB of the macOS app was image-webp and gif.
const SYSTEM_DECODED_ON_MACOS: [&str; 2] = ["gif", "webp"];
const DROPPED_IMAGE_FEATURES: [&str; 10] = [
    "avif", "dds", "exr", "ff", "hdr", "ico", "jpeg", "pnm", "qoi", "tiff",
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The `features = [...]` list of one `[dependencies.<name>]` (or `[target.<name>]` variant) table.
fn dependency_features(manifest: &str, table: &str) -> Option<Vec<String>> {
    let mut in_table = false;
    let mut in_features = false;
    let mut found = Vec::new();
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            if in_table {
                break;
            }
            in_table = line == table;
            continue;
        }
        if !in_table {
            continue;
        }
        if in_features {
            if line.starts_with(']') {
                in_features = false;
                continue;
            }
        } else if line.starts_with("features") {
            in_features = line.contains('[') && !line.contains(']');
        } else {
            continue;
        }
        for token in line.split(&['[', ']', ',', '"', '='][..]) {
            let token = token.trim();
            if !token.is_empty()
                && token != "features"
                && token.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            {
                found.push(token.to_string());
            }
        }
    }
    Some(found)
}

/// `bmp` is `Some(true)` on full Windows tables, `Some(false)` on full non-Windows tables, and
/// `None` on gpui-pre's additive cfg(windows) table (that one only adds `bmp`; the base table
/// supplies the shared set). `gif_webp` says whether the table must carry gif and webp (it reaches
/// Windows) or must not (it reaches macOS, where ImageIO decodes them).
fn check_image_features(manifest_path: &Path, table: &str, bmp: Option<bool>, gif_webp: bool) {
    let manifest = std::fs::read_to_string(manifest_path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", manifest_path.display()));
    let features = dependency_features(&manifest, table).unwrap_or_else(|| {
        panic!(
            "no features list for {table} in {}",
            manifest_path.display()
        )
    });
    if bmp.is_some() {
        for kept in KEPT_IMAGE_FEATURES {
            assert!(
                features.iter().any(|f| f == kept),
                "RULE image-codecs: {} must keep image feature {kept} (gpui-pre uses the decoder). \
                 FIX: restore it in the vendored manifest. READ: native/vendor/README.md",
                manifest_path.display()
            );
        }
    }
    if bmp.is_some() {
        for f in SYSTEM_DECODED_ON_MACOS {
            assert_eq!(
                gif_webp,
                features.iter().any(|g| g == f),
                "RULE image-codecs: {} carries the wrong {f} setting for {table}: Windows keeps the \
                 `image` decoder, macOS decodes {f} with ImageIO and must not link it. \
                 FIX: match the target tables in the vendored manifests. READ: native/vendor/README.md",
                manifest_path.display()
            );
        }
    }
    if let Some(bmp) = bmp {
        assert_eq!(
            bmp,
            features.iter().any(|f| f == "bmp"),
            "RULE image-codecs: {} carries the wrong bmp setting: only the Windows tables keep it \
             for the clipboard's CF_DIB read; everywhere else its decoder tables are dead bytes. \
             FIX: match cfg(windows) in the vendored manifests. READ: native/vendor/README.md",
            manifest_path.display()
        );
    } else {
        assert!(
            features.iter().all(|f| f == "bmp"),
            "RULE image-codecs: {}'s additive cfg(windows) table may only add bmp on top of the \
             shared set. FIX: keep it to features = [\"bmp\"]. READ: native/vendor/README.md",
            manifest_path.display()
        );
    }
    for dropped in DROPPED_IMAGE_FEATURES {
        assert!(
            !features.iter().any(|f| f == dropped),
            "RULE image-codecs: {} re-enables the {dropped} codec the app never decodes. \
             FIX: drop it from the vendored manifest. READ: native/vendor/README.md",
            manifest_path.display()
        );
    }
}

/// Whether `manifest`'s `[patch.crates-io]` table patches `krate` to `vendor/<krate>` (a line elsewhere,
/// or commented out, is no patch).
fn patches_crates_io(manifest: &str, krate: &str) -> bool {
    let want = format!("{krate} = {{ path = \"vendor/{krate}\" }}");
    let mut in_patch = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_patch = line == "[patch.crates-io]";
        } else if in_patch && line == want {
            return true;
        }
    }
    false
}

#[test]
fn the_patch_check_reads_only_the_patch_crates_io_table() {
    let line = "gpui-pre = { path = \"vendor/gpui-pre\" }";
    let patched = format!("[workspace]\n\n[patch.crates-io]\n{line}\n\n[profile.release]\n");
    assert!(patches_crates_io(&patched, "gpui-pre"), "positive control");
    let elsewhere = format!(
        "[workspace.dependencies]\n{line}\n\n[patch.crates-io]\nother = {{ path = \"x\" }}\n"
    );
    assert!(
        !patches_crates_io(&elsewhere, "gpui-pre"),
        "a [workspace.dependencies] line is not a patch"
    );
    let commented = format!("[patch.crates-io]\n# {line}\n");
    assert!(
        !patches_crates_io(&commented, "gpui-pre"),
        "a commented-out line is not a patch"
    );
}

#[test]
fn gpui_pre_image_codecs_stay_trimmed_to_the_used_set() {
    let root = root();

    let native_manifest =
        std::fs::read_to_string(root.join("native/Cargo.toml")).expect("read native/Cargo.toml");
    assert!(
        patches_crates_io(&native_manifest, "gpui-pre"),
        "RULE image-codecs: native/Cargo.toml must patch crates-io gpui-pre to vendor/gpui-pre \
         so its image codec list is ours to trim. READ: native/vendor/README.md"
    );

    check_image_features(
        &root.join("native/vendor/gpui-pre/Cargo.toml"),
        "[dependencies.image]",
        Some(false),
        false,
    );
    check_image_features(
        &root.join("native/vendor/gpui-pre/Cargo.toml"),
        "[target.'cfg(windows)'.dependencies.image]",
        None,
        false,
    );
    let gpui_pre = std::fs::read_to_string(root.join("native/vendor/gpui-pre/Cargo.toml")).unwrap();
    let off_macos = dependency_features(
        &gpui_pre,
        "[target.'cfg(not(target_os = \"macos\"))'.dependencies.image]",
    )
    .unwrap_or_default();
    assert_eq!(
        off_macos, SYSTEM_DECODED_ON_MACOS,
        "RULE image-codecs: gpui-pre's cfg(not(target_os = \"macos\")) image table carries exactly gif and webp, \
         the decoders gpui-pre uses where no system decoder takes them. READ: native/vendor/README.md"
    );
    check_image_features(
        &root.join("native/vendor/gpui-pre-windows/Cargo.toml"),
        "[target.'cfg(target_os = \"windows\")'.dependencies.image]",
        Some(true),
        true,
    );
    // Ticket 1059: on macOS the Metal renderer and the AppKit platform re-enabled every codec
    // (16.38 MiB app against the then 15 MiB budget; the cap is now 17 MiB, see AGENTS.md); both are vendored and patched like the two above.
    for (krate, table) in [
        (
            "gpui-pre-apple",
            "[target.'cfg(any(target_os = \"macos\", target_os = \"ios\"))'.dependencies.image]",
        ),
        (
            "gpui-pre-macos",
            "[target.'cfg(target_os = \"macos\")'.dependencies.image]",
        ),
    ] {
        assert!(
            patches_crates_io(&native_manifest, krate),
            "RULE image-codecs: native/Cargo.toml must patch crates-io {krate} to vendor/{krate} \
             so its image codec list is ours to trim. READ: native/vendor/README.md"
        );
        check_image_features(
            &root.join(format!("native/vendor/{krate}/Cargo.toml")),
            table,
            Some(false),
            false,
        );
    }

    let gpui_manifest =
        std::fs::read_to_string(root.join("native/vendor/gpui-pre/Cargo.toml")).unwrap();
    let resvg = dependency_features(&gpui_manifest, "[dependencies.resvg]")
        .expect("resvg features in vendored gpui-pre");
    assert!(
        !resvg.iter().any(|f| f == "raster-images"),
        "RULE image-codecs: resvg raster-images pulls gif, image-webp and zune-jpeg for \
         rasters embedded in SVGs the app does not ship. FIX: drop it from the vendored manifest."
    );
}
