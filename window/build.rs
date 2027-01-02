//! Nova's icons as `<i:name/>`. First those the owner chose one by one, from four kits (`icons`); what is not
//! chosen yet comes from `../assets/icons`. One drawn for a size of its own (`plus.12.svg`) is `<i:plus-12/>`.

use std::io::{Error, Result};
use std::path::Path;

/// The newer heap of Windows, from version 2004 on; an older one passes over the line. The one a program gets otherwise keeps
/// 30 MB of holes that the kit leaves when it reads its shaders, and gives them back to nobody. The rest is for the one question
/// of the system's that comes without a window of ours, "Take Nova off?": in today's look, and sharp on every screen.
#[cfg(windows)]
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <heapType xmlns="http://schemas.microsoft.com/SMI/2020/WindowsSettings">SegmentHeap</heapType>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>"#;

/// What the window calls it, and which drawing that is.
const CHOSEN: &[(&str, &str)] = &[
    ("cell", "own/cell"),
    ("asks", "own/cell-asks"),
    ("done", "own/cell-done"),
    ("skipped", "own/cell-skipped"),
    ("wrong", "own/cell-error"),
    ("holds", "own/cell-pause"),
    ("waits", "own/cell-waits"),
    ("limit", "own/cell-limit"),
    ("stopped", "own/cell-stopped"),
    ("rests", "own/rests"),
    ("stop", "own/stop"),
    ("works", "phosphor/play-fill"),
    ("pin", "phosphor/push-pin"),
    ("pinned", "phosphor/push-pin-fill"),
    ("settle", "phosphor/check"),
    ("sides", "phosphor/arrows-horizontal"),
    ("inbox", "carbon/email"),
    ("sent", "carbon/send"),
    ("plus", "carbon/add"),
    ("subtract", "carbon/subtract"),
    ("star", "carbon/star"),
    ("starred", "carbon/star-filled"),
    ("arrow-up", "send"),
    ("sidebar", "carbon/open-panel-left"),
    ("search", "carbon/search"),
    ("message-square", "own/chat"),
    ("chat-new", "own/chat-new"),
    ("file-text", "carbon/document"),
    ("globe", "own/page"),
    ("terminal", "own/terminal"),
    ("sound", "own/sound"),
    ("silent", "own/silent"),
    ("hears", "own/hears"),
    ("looks", "own/looks"),
    // How Nova looks. The one before is a camera.
    ("half", "own/half"),
    ("users", "material/group-outline-sharp"),
    ("pencil", "carbon/edit"),
    ("check", "carbon/checkmark"),
    ("check-12", "carbon/checkmark"),
    ("arrow-right", "carbon/arrow-right"),
    ("arrow-left", "carbon/arrow-left"),
    ("x", "carbon/close"),
    ("folder", "own/folder"),
    ("goal", "material/checklist-sharp"),
    ("plan", "own/plan"),
    ("diff", "material/difference-outline-sharp"),
    ("refresh-cw", "carbon/renew"),
    ("filter", "own/filter"),
    ("time", "carbon/time"),
    ("split", "carbon/split-screen"),
    ("split-below", "own/split-below"),
    ("undo", "carbon/undo"),
    ("sweep", "carbon/clean"),
    ("replied", "own/replied"),
    ("redo", "carbon/redo"),
    ("paste", "carbon/document-import"),
    ("select-all", "carbon/checkbox-checked"),
    ("more-horizontal", "carbon/overflow-menu-horizontal"),
    // What a computer is, see `nova_model::computer::Kind`. A window or a screen is no computer.
    ("macbook", "own/macbook"),
    ("desktop", "own/desktop"),
    ("imac", "own/imac"),
    ("studio", "own/studio"),
    ("mini", "own/mini"),
    ("tower", "own/tower"),
    ("server", "own/server"),
    ("away", "own/away"),
    ("unheard", "own/unheard"),
    ("monitor", "own/monitor"),
    ("git-branch", "carbon/branch"),
    ("layout", "own/workspace"),
    ("chevron-down-12", "phosphor/caret-down-bold"),
    ("chevron-right-12", "phosphor/caret-right-bold"),
    ("settings", "own/settings"),
    ("usage", "own/usage"),
    ("may-all", "own/may-all"),
    ("may-asks", "own/may-asks"),
    ("may-auto", "own/may-auto"),
    ("may-reads", "own/may-reads"),
    ("processor", "own/processor"),
    ("memory", "own/memory"),
    ("disk", "own/disk"),
    ("network", "own/network"),
    ("claude", "claude"),
    ("codex", "codex"),
    ("gemini", "gemini"),
    ("antigravity", "antigravity"),
    ("grok", "grok"),
    ("cursor", "cursor"),
    ("opencode", "opencode"),
    ("omp", "omp"),
    ("devin", "devin"),
    ("phone", "own/phone"),
    ("plug", "carbon/plug"),
    ("hand", "own/hand"),
    ("pointer", "own/pointer"),
    ("larger", "carbon/maximize"),
    ("smaller", "carbon/minimize"),
    ("code", "carbon/code"),
    ("view", "carbon/view"),
    ("grid", "carbon/grid"),
    ("solid", "carbon/cube"),
    ("video", "carbon/video"),
    ("image", "carbon/image"),
    ("table", "carbon/table"),
    ("list", "carbon/list"),
    ("sound-file", "carbon/headphones"),
    ("canvas", "own/canvas"),
    ("library", "own/library"),
    ("skill", "own/skill"),
    ("key", "own/key"),
    ("keyboard", "own/keyboard"),
    ("bell", "own/bell"),
    ("box", "own/box"),
    ("draw-arrow", "own/arrow"),
    ("words", "own/words"),
    ("filled", "own/filled"),
    ("full", "own/full"),
    ("free", "own/free"),
    ("draw-frame", "own/frame"),
    ("draw-circle", "own/circle"),
    ("draw-diamond", "own/diamond"),
    ("draw-triangle", "own/triangle"),
    ("draw-cylinder", "own/cylinder"),
    ("draw-note", "own/note"),
    ("draw-line", "own/line"),
    ("draw-marker", "own/marker"),
    ("draw-eraser", "own/eraser"),
];

fn long_ago(path: &Path) -> Result<()> {
    let mut opens = std::fs::OpenOptions::new();
    // Only to write its times, and a folder too.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        std::os::windows::fs::OpenOptionsExt::access_mode(&mut opens, 0x100),
        0x0200_0000,
    );
    #[cfg(not(windows))]
    opens.read(true);
    opens.open(path)?.set_modified(std::time::UNIX_EPOCH)
}

fn main() -> Result<()> {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        // A fingerprint as that of card::note, without reading the bundle on a warm start.
        let mut bytes = vec![];
        for it in ["src/shaders.bin", "src/shaders-small.bin", "src/shaders-known.bin"] {
            println!("cargo::rerun-if-changed={it}");
            bytes.extend(std::fs::read(it)?);
        }
        let sum =
            bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |all, b| (all ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
        println!("cargo::rustc-env=NOVA_SHADER_BUNDLE={sum:016x}");
    }
    // A Mac puts the addresses into a page of the program itself then, when the page is read. Else each process of Nova writes
    // all of them when it starts and keeps those 5 MB, and there is one for each agent at work.
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|it| it == "macos") {
        println!("cargo::rustc-link-arg-bins=-Wl,-fixup_chains");
    }
    let to = Path::new(&std::env::var("OUT_DIR").map_err(Error::other)?).join("svg");
    if to.exists() {
        std::fs::remove_dir_all(&to)?;
    }
    std::fs::create_dir_all(&to)?;
    println!("cargo::rerun-if-changed=../assets/icons");
    println!("cargo::rerun-if-changed=icons");
    for file in std::fs::read_dir("../assets/icons")? {
        let path = file?.path();
        if path.extension().is_some_and(|it| it == "svg")
            && let Some(name) = path.file_stem().and_then(|name| name.to_str())
        {
            std::fs::copy(&path, to.join(format!("{}.svg", name.replace('.', "-"))))?;
        }
    }
    for &(name, file) in CHOSEN {
        let drawing = std::fs::read_to_string(format!("icons/{file}.svg"))?;
        std::fs::write(to.join(format!("{name}.svg")), on_16(&drawing).ok_or_else(|| Error::other(file))?)?;
    }
    // Who makes a service one connects: `Icon::ServiceLinear`.
    for file in std::fs::read_dir("icons/services")? {
        let path = file?.path();
        if let Some(name) = path.file_stem().and_then(|name| name.to_str()) {
            let drawing = std::fs::read_to_string(&path)?.replacen("<svg ", "<svg fill=\"currentColor\" ", 1);
            let drawing = on_16(&drawing).ok_or_else(|| Error::other(name.to_owned()))?;
            std::fs::write(to.join(format!("service-{name}.svg")), drawing)?;
        }
    }
    // The drawings of those who help, in the order in which they are given out.
    let mut who = std::fs::read_dir("icons/own/who")?
        .map(|it| Ok(it?.file_name().to_string_lossy().into_owned()))
        .collect::<Result<Vec<_>>>()?;
    who.sort();
    let mut all = String::new();
    for file in &who {
        let drawing = std::fs::read_to_string(format!("icons/own/who/{file}"))?;
        std::fs::write(to.join(format!("who-{file}")), on_16(&drawing).ok_or_else(|| Error::other(file.clone()))?)?;
        let (number, name) = file.trim_end_matches(".svg").split_once('-').ok_or_else(|| Error::other(file.clone()))?;
        all += &format!("Icon::Who{number}{}{},", name[..1].to_uppercase(), &name[1..]);
    }
    std::fs::write(to.with_file_name("who.rs"), format!("pub const WHO: [Icon; {}] = [{all}];", who.len()))?;
    stencil_icons_build::generate(&[&to], "Icon", "spark");
    // The kit tells cargo to watch the folder it read. Written just now, it was newer than this run each time, so every
    // build compiled the whole window again although nothing had changed.
    for file in std::fs::read_dir(&to)? {
        long_ago(&file?.path())?;
    }
    long_ago(&to)?;
    // Explorer reads this resource. The running window sets its icon in start.rs.
    println!("cargo::rerun-if-changed=../assets/nova.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../assets/nova.ico")
        .set("ProductName", "Nova")
        .set("FileDescription", "Nova")
        .set_manifest(MANIFEST)
        .compile()?;
    Ok(())
}

/// The same drawing on a square of 16. The kit lets the look decide how large such a one is, and any other is as large as
/// its square says.
fn on_16(svg: &str) -> Option<String> {
    let (open, rest) = svg.split_at(svg.find('>')? + 1);
    let inside = rest.trim_end().strip_suffix("</svg>")?;
    let seen = open.split("viewBox=\"").nth(1)?.split('"').next()?;
    let [x, y, wide, _] = seen.split(' ').map(|it| it.parse().ok()).collect::<Option<Vec<f32>>>()?.try_into().ok()?;
    let (part, x, y) = (16.0 / wide, -x, -y);
    let kept: String = [" fill=\"", " stroke=\"", " stroke-width=\"", " stroke-linecap=\"", " stroke-linejoin=\""]
        .iter()
        .filter_map(|name| Some(format!("{name}{}\"", open.split(name).nth(1)?.split('"').next()?)))
        .collect();
    Some(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 16 16\"><g transform=\"scale({part}) translate({x} {y})\"{kept}>{inside}</g></svg>"
    ))
}
