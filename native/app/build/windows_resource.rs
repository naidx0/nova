//! The Windows resource sequence.exe carries: the app icon and the version info Explorer, the Start menu and Task
//! Manager read. Shared by build.rs and tests/windows_resource.rs, so the test checks the plan the build runs.

/// The icon's folder, relative to native/app. native/tools/make_windows_icon.py writes the .ico from the macOS art.
pub const DIR: &str = "resources/windows";
pub const ICON: &str = "nova.ico";
/// Every size the .ico holds: 16 to 32 for small icons and the taskbar at 100 to 200% scale, 40 to 64 for large
/// icons at those scales, 256 for Explorer's big views and Start tiles.
pub const SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];

/// The resource script for `target_os` (Cargo's CARGO_CFG_TARGET_OS), or None when the target is not Windows.
pub fn rc(target_os: &str, version: &str) -> Option<String> {
    if target_os != "windows" {
        return None;
    }
    let mut n = version.split(|c: char| !c.is_ascii_digit()).map(|p| p.parse::<u16>().unwrap_or(0));
    let (a, b, c) = (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0));
    let core = format!("{a}.{b}.{c}");
    // Id 1: GPUI's Windows platform loads the window-class icon (title bar, taskbar, Alt-Tab) as resource 1.
    // FILEOS 0x40004 is VOS_NT_WINDOWS32 and FILETYPE 0x1 is VFT_APP (winver.h, written out so no include is needed).
    Some(format!(
        r#"1 ICON "{ICON}"

1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
FILEFLAGSMASK 0x3F
FILEFLAGS 0x0
FILEOS 0x40004
FILETYPE 0x1
FILESUBTYPE 0x0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Sequence Nova"
      VALUE "FileVersion", "{core}"
      VALUE "InternalName", "sequence"
      VALUE "OriginalFilename", "sequence.exe"
      VALUE "ProductName", "Sequence Nova"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    ))
}
