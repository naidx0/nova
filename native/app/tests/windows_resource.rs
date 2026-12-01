//! The Windows app identity (owner, Nov 29 2026, from the Start menu: "Sequence Nova doesn't have a thing attached to it
//! like an icon"). build.rs embeds `resources/windows/nova.ico` and the version info in sequence.exe on Windows targets
//! and does nothing on others; this reads the same plan build.rs runs, and the committed .ico itself.

#[path = "../build/windows_resource.rs"]
mod windows_resource;

use std::path::Path;

#[test]
fn windows_targets_embed_the_icon_and_the_version() {
    let rc = windows_resource::rc("windows", "0.4.2").expect("a Windows target gets a resource script");
    // Resource 1: GPUI's Windows platform loads its window-class icon (title bar, taskbar, Alt-Tab) with
    // LoadImageW(module, 1, IMAGE_ICON) (vendor/gpui-pre-windows/src/platform.rs `load_icon`), so it must be id 1.
    assert!(rc.contains(&format!("1 ICON \"{}\"", windows_resource::ICON)), "{rc}");
    assert!(rc.contains("VALUE \"ProductName\", \"Sequence Nova\""), "{rc}");
    assert!(rc.contains("VALUE \"FileDescription\", \"Sequence Nova\""), "{rc}");
    assert!(rc.contains("VALUE \"ProductVersion\", \"0.4.2\""), "{rc}");
    assert!(rc.contains("FILEVERSION 0,4,2,0") && rc.contains("PRODUCTVERSION 0,4,2,0"), "{rc}");
    assert!(rc.contains("VALUE \"OriginalFilename\", \"sequence.exe\""), "{rc}");
    let pre = windows_resource::rc("windows", "1.2.3-beta.4").unwrap();
    assert!(pre.contains("FILEVERSION 1,2,3,0"), "a pre-release keeps its numeric core: {pre}");
}

#[test]
fn other_targets_get_no_resource() {
    for os in ["macos", "linux", "ios", "android", ""] {
        assert!(windows_resource::rc(os, "0.1.0").is_none(), "{os} must not get a Windows resource");
    }
}

#[test]
fn the_icon_carries_every_windows_size() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(windows_resource::DIR).join(windows_resource::ICON);
    let ico = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let u16le = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]);
    let u32le = |i: usize| u32::from_le_bytes([ico[i], ico[i + 1], ico[i + 2], ico[i + 3]]);
    assert_eq!((u16le(0), u16le(2)), (0, 1), "an ICONDIR header (reserved 0, type 1 icon)");
    let mut sizes = Vec::new();
    for n in 0..usize::from(u16le(4)) {
        let e = 6 + 16 * n;
        let side = |b: u8| if b == 0 { 256 } else { u32::from(b) };
        let (w, h) = (side(ico[e]), side(ico[e + 1]));
        assert_eq!(w, h, "square frames");
        assert_eq!(u16le(e + 6), 32, "{w}px: 32-bit colour with alpha");
        let (len, at) = (u32le(e + 8) as usize, u32le(e + 12) as usize);
        let frame = &ico[at..at + len];
        assert_eq!(&frame[..8], b"\x89PNG\r\n\x1a\n", "{w}px: a PNG frame");
        let ihdr = |i: usize| u32::from_be_bytes([frame[i], frame[i + 1], frame[i + 2], frame[i + 3]]);
        assert_eq!((ihdr(16), ihdr(20)), (w, h), "{w}px: the PNG is the size the directory says");
        sizes.push(w);
    }
    sizes.sort_unstable();
    assert_eq!(sizes, windows_resource::SIZES, "16 to 256: small icons, the taskbar at 100 to 250% scale, and tiles");
}
