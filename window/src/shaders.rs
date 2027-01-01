//! What the graphics card runs is compiled once and kept, so that a start never waits for it twice.
//!
//! [`keep`] comes before the graphics card is opened, at every start. `nova-window shaders` is [`make`]: setup runs it with
//! the program it copied, before anybody opens it, so that the first window finds everything there. On a Mac the system
//! keeps them too, by the name in the bundle, so it has to be that very program.

use std::{
    path::Path,
    time::{Duration, Instant},
};

#[cfg(windows)]
use stencil_ui::gfx::gpu::d3d11::known;
use stencil_ui::gfx::{self, Gpu, GpuOptions, gpu::cache};

/// From now on what is compiled stays in a folder of this version in `root`. Of the others only the last one stays: a
/// new version makes its own while this one still runs, and this one may be opened again before that. The kit's own marks
/// stay, they remember a graphics driver that failed.
pub fn keep(root: &Path, version: &str) {
    let others = std::fs::read_dir(root).into_iter().flatten().flatten();
    // The notes of `card` belong to no version.
    let notes = |it: &std::ffi::OsStr| it.to_string_lossy().starts_with("drawn-");
    let others = others
        .filter(|it| it.file_name() != version && !cache::outlives_update(&it.file_name()) && !notes(&it.file_name()));
    let mut others: Vec<_> = others.map(|it| (it.metadata().and_then(|it| it.modified()).ok(), it.path())).collect();
    others.sort();
    others.pop();
    for (_, path) in others {
        // One that is still in use goes at the next start.
        let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
    }
    gfx::set_shader_cache(root.join(version));
    #[cfg(windows)]
    known::know(KNOWN);
}

/// Puts the finished ones that this program brings along into the folder of its version, by the names they have on this
/// computer. A new compiler changes every name. A rebuild can bring different shaders under the same version.
/// True when they are there, and those are all: with Direct3D 11 the kit asks for the same ones on every card, and without a card
/// for some small ones beside them.
#[cfg(windows)]
pub fn give(dir: &Path) -> bool {
    let Some(compiler) = compiler() else { return false };
    let mark = dir.join("brought");
    let expected = format!("{}\n{compiler}", env!("NOVA_SHADER_BUNDLE"));
    if std::fs::read(&mark).is_ok_and(|given| given == expected.as_bytes()) {
        return true;
    }
    let mut whole = true;
    for bytes in BROUGHT {
        // One after the other: this runs in the window too, and its heap never gives back what it once had.
        for it in crate::brought::ones(bytes) {
            let Some(it) = it else { return false };
            let key = key(&it, &compiler);
            key.store(dir, &it.code);
            // The kit tells nobody when it could not be written, and compiles it at every start: up to 15 s for one.
            whole &= key.path(dir).is_file();
        }
    }
    whole && std::fs::write(mark, expected).is_ok()
}

/// The whole ones, and the small ones of a Windows without a graphics card.
#[cfg(windows)]
const BROUGHT: [&[u8]; 2] = [include_bytes!("shaders.bin"), include_bytes!("shaders-small.bin")];

/// Which of them belong to which shader of the kit. Without it the kit translates every shader at every start, only to learn
/// that: 4 MB, for as long as the window is open.
#[cfg(windows)]
const KNOWN: &[u8] = include_bytes!("shaders-known.bin");

/// The name of a finished one on this computer.
#[cfg(windows)]
fn key(it: &crate::brought::One, compiler: &str) -> cache::Key {
    let source = cache::digest(&(&*it.source, &*it.entry));
    cache::Key::new("dxbc", &(source, &*it.profile, it.flags, compiler))
}

/// What tells this compiler from another, word for word as the kit has it (`identity` in its `fxc.rs`): a test says when that
/// is no longer so.
#[cfg(windows)]
fn compiler() -> Option<String> {
    use windows::Win32::System::LibraryLoader::{GetModuleFileNameW, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    use windows::core::w;
    let mut path = [0; 1024];
    // SAFETY: the system's own library, which the kit loads right after this and nobody lets go; it writes no more than fits.
    let long = unsafe {
        let it = LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        GetModuleFileNameW(Some(it), &mut path)
    };
    let path = String::from_utf16_lossy(path.get(..long as usize)?);
    let is = std::fs::metadata(&path).ok()?;
    Some(format!("{path} {} {:?}", is.len(), is.modified().ok()))
}

/// The kit gives the last ones that the first picture needs to its threads for what has time, and then the picture waits for
/// them. Beside a busy build those had no turn for ten seconds. So they come first until that picture is there.
#[cfg(target_os = "macos")]
pub fn hurries(on: bool) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use stencil_thread::{Qos, pool, set};
    static HURRIES: AtomicBool = AtomicBool::new(false);
    if HURRIES.swap(on, Relaxed) != on {
        pool(Qos::Utility).spawn_broadcast(move |_| set(if on { Qos::Interactive } else { Qos::Utility }));
    }
}

/// Compiles it without a window and waits until it is on the disk. Call [`keep`] first. Not `all`: only what the first
/// picture needs. The window makes the rest after it is there, as the kit always does.
pub fn make(options: GpuOptions, all: bool) -> Result<(), String> {
    // With a mark the kit leaves the folder alone, and only the system keeps what is compiled.
    let marked = cache::dir().and_then(Path::parent).is_none_or(|root| holds(root, "mark"));
    // As the window does: what rolls the numbers has some of its own.
    <stencil_effects::Effects as stencil_ui::Plugin>::register();
    crate::ribbon::knows();
    let gpu = Gpu::with_options(options).map_err(|e| e.to_string())?;
    gpu.warm();
    // A Mac writes everything at once at the end, and it is done in two seconds.
    if all || !cfg!(windows) {
        gpu.warm_background();
        // That of the ribbon has a thread of its own there.
        let until = Instant::now() + Duration::from_secs(20);
        while !crate::ribbon::ready() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    gpu.device.keep_pipelines();
    drop(gpu);
    // Metal writes when the last thread lets go of the card. A program that ends while it writes leaves a mark itself,
    // and with that no later start uses the folder until the system is updated.
    if cfg!(target_os = "macos") && !marked && !written(Duration::from_secs(20)) {
        return Err("The shaders were not written.".into());
    }
    Ok(())
}

fn written(most: Duration) -> bool {
    let Some(dir) = cache::dir() else { return false };
    let until = Instant::now() + most;
    while Instant::now() < until {
        if holds(dir, "mtlar") && !dir.parent().is_some_and(|root| holds(root, "mark")) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    false
}

/// Whether a file of this kind is in the folder.
fn holds(dir: &Path, kind: &str) -> bool {
    std::fs::read_dir(dir).into_iter().flatten().flatten().any(|it| it.path().extension().is_some_and(|e| e == kind))
}

#[cfg(test)]
mod tests {
    use super::keep;
    use stencil_ui::{Document, ui};

    /// Where Windows has no card it draws with a made up one (WARP), and that one lost the lowest line of a pane when it stood
    /// on an odd row: the pixels over it said that they need no paint, and those on it went by that.
    #[test]
    fn a_thin_edge_is_whole_on_all_four_sides_wherever_it_stands() {
        const SIZE: u32 = 200;
        let gpu = crate::tests::gpu();
        let mut renderer = stencil_ui::gfx::Renderer::new(&gpu);
        let mut lost = vec![];
        for (what, edge) in [
            ("of a gradient", "-stencil-rim: linear-gradient(#fff, #fff); -stencil-rim-width: 1px"),
            ("of four colours", "border: 1px solid; border-color: #ff0000 #00ff00 #0000ff #ffff00"),
        ] {
            for (left, top, round) in (0..8).map(|n| (40 + n % 2, 40 + n / 2 % 2, n / 4 * 16)) {
                let mut doc = Document::new();
                doc.set_viewport(SIZE as f32, SIZE as f32, 1.0);
                let body = doc.body();
                doc.set_style(body, "margin: 0; background: black");
                let style = format!(
                    "position: absolute; box-sizing: border-box; left: {left}px; top: {top}px; width: 120px; height: 110px; \
                     border-radius: {round}px; {edge}"
                );
                let it = &mut doc;
                ui!(retain it, body => <div style={style}></div>);
                doc.update(0.0);
                let ground = doc.canvas_color();
                let (scene, fonts) = doc.frame(&gpu, &mut renderer);
                let image = renderer.render_to_image(&gpu, scene, fonts, SIZE, SIZE, 1.0, ground);
                let at = |x: u32, y: u32| image.pixels[(y * SIZE + x) as usize].rgb().0;
                let (right, foot, x, y) = (left + 119, top + 109, left + 60, top + 55);
                let four = what == "of four colours";
                for (side, x, y, colour) in [
                    ("top", x, top, [255, 0, 0]),
                    ("right", right, y, [0, 255, 0]),
                    ("foot", x, foot, [0, 0, 255]),
                    ("left", left, y, [255, 255, 0]),
                ] {
                    let (is, wants) = (at(x, y), if four { colour } else { [255; 3] });
                    // A gradient is spread by up to one grey of 255, so that no steps are seen in it.
                    if is.iter().zip(wants).any(|(a, b): (&u8, u8)| a.abs_diff(b) > 1) {
                        lost.push(format!("{side} {what} at {left}, {top}, round {round}: {is:?}"));
                    }
                }
            }
        }
        assert!(lost.is_empty(), "{}", lost.join("\n"));
    }

    /// The kit finds what `give` put there and compiles nothing else. When this is red after a change of the kit:
    /// `cargo run --example shaders -- src/shaders.bin`.
    #[cfg(windows)]
    #[test]
    fn the_kit_finds_every_shader_that_was_brought() {
        use std::{collections::BTreeSet, path::Path};
        // The folder of the kit can be named once in a program, so this one is a program of its own.
        const DIR: &str = "NOVA_TEST_BROUGHT";
        if let Some(dir) = std::env::var_os(DIR) {
            super::gfx::set_shader_cache(dir.clone().into());
            super::make(super::GpuOptions::default(), true).unwrap();
            // Nobody told it what is known, so it translated them all.
            std::fs::write(Path::new(&dir).join("translated"), super::known::translated()).unwrap();
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let names = |dir: &Path| -> BTreeSet<_> {
            let all = dir.read_dir().unwrap().map(|it| it.unwrap());
            all.filter(|it| it.path().extension().is_some_and(|e| e == "dxbc"))
                .map(|it| (it.metadata().unwrap().len(), it.path()))
                .collect()
        };
        assert!(super::give(dir.path()));
        let given = names(dir.path());
        assert!(given.len() > 40, "{}", given.len());
        // Of the three smallest, which take no time, at least one is asked for on every card.
        given.iter().take(3).for_each(|(_, it)| std::fs::remove_file(it).unwrap());
        let me = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "shaders::tests::the_kit_finds_every_shader_that_was_brought"])
            .env(DIR, dir.path())
            .output()
            .unwrap();
        assert!(me.status.success(), "{}", String::from_utf8_lossy(&me.stdout));
        let after = names(dir.path());
        assert_eq!(after.difference(&given).count(), 0, "the kit compiled another one: they are to be written anew");
        assert!(after.len() > given.len() - 3, "the kit does not look here");
        let translated = std::fs::read(dir.path().join("translated")).unwrap();
        let (translated, known) = (translated.as_chunks().0, super::KNOWN.as_chunks::<{ super::known::ROW }>().0);
        assert!(!translated.is_empty());
        let others = translated.iter().filter(|it| !known.contains(it)).count();
        assert_eq!(others, 0, "of {} it translates in another way: they are to be written anew", translated.len());
    }

    /// As at a start of the window, which finds them there.
    #[cfg(windows)]
    #[test]
    fn a_start_on_windows_translates_nothing_that_was_brought() {
        const ROOT: &str = "NOVA_TEST_KNOWN";
        if let Some(root) = std::env::var_os(ROOT) {
            keep(root.as_ref(), "1.0");
            super::make(super::GpuOptions::default(), true).unwrap();
            let translated = super::known::translated().len() / super::known::ROW;
            assert_eq!(translated, 0, "so many were translated");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        assert!(super::give(&root.path().join("1.0")));
        let me = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "shaders::tests::a_start_on_windows_translates_nothing_that_was_brought"])
            .env(ROOT, root.path())
            .output()
            .unwrap();
        assert!(me.status.success(), "{}", String::from_utf8_lossy(&me.stdout));
    }

    /// Its file has 5 MB, and every window opened it only to learn what it is called.
    #[cfg(windows)]
    #[test]
    fn a_start_on_windows_that_compiles_nothing_loads_no_compiler() {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::core::w;
        const ROOT: &str = "NOVA_TEST_NO_COMPILER";
        if let Some(root) = std::env::var_os(ROOT) {
            let root = std::path::Path::new(&root);
            keep(root, "1.0");
            assert!(super::give(&root.join("1.0")));
            super::make(super::GpuOptions::default(), true).unwrap();
            // SAFETY: it only asks.
            let there = unsafe { GetModuleHandleW(w!("d3dcompiler_47.dll")) };
            assert!(there.is_err(), "the compiler is there");
            return;
        }
        let root = tempfile::tempdir().unwrap();
        assert!(super::give(&root.path().join("1.0")));
        let me = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "shaders::tests::a_start_on_windows_that_compiles_nothing_loads_no_compiler"])
            .env(ROOT, root.path())
            .output()
            .unwrap();
        assert!(me.status.success(), "{}", String::from_utf8_lossy(&me.stdout));
    }

    /// Not finished, the program of a ribbon takes the compiler of Windows more than ten seconds, and the window waits for it.
    /// The control: with its own one gone the kit makes it, and this test sees that.
    #[cfg(windows)]
    #[test]
    fn the_first_ribbon_on_windows_compiles_nothing() {
        const DIR: &str = "NOVA_TEST_RIBBON";
        if let Some(dir) = std::env::var_os(DIR) {
            super::gfx::set_shader_cache(dir.into());
            return crate::ribbon::tests::has_its_colours();
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(super::give(dir.path()));
        let compiler = super::compiler().unwrap();
        let mut its: Vec<_> = super::BROUGHT.into_iter().flat_map(|it| crate::brought::unpacked(it).unwrap()).collect();
        its.retain(|it| it.source.contains("rb_sheet"));
        let its: Vec<_> = its.iter().map(|it| super::key(it, &compiler).path(dir.path())).collect();
        assert!(!its.is_empty() && its.iter().all(|it| it.is_file()), "the ribbon's own was not brought: {its:?}");
        let all = || {
            dir.path().read_dir().unwrap().map(|it| it.unwrap().file_name()).collect::<std::collections::BTreeSet<_>>()
        };
        let draws = || {
            let mut me = std::process::Command::new(std::env::current_exe().unwrap());
            me.args(["--exact", "shaders::tests::the_first_ribbon_on_windows_compiles_nothing"]);
            let me = me.env(DIR, dir.path()).output().unwrap();
            assert!(me.status.success(), "{}", String::from_utf8_lossy(&me.stdout));
        };
        let given = all();
        draws();
        assert_eq!(all(), given, "something was compiled for it");
        its.iter().for_each(|it| std::fs::remove_file(it).unwrap());
        draws();
        assert!(its.iter().any(|it| it.is_file()), "nobody asked for it, so this test sees nothing");
    }

    /// Not a test: `Look: windows:window:test(the_finished_shaders_written_anew)` keeps `shaders.bin`, `shaders-small.bin`,
    /// `shaders-known.bin` and `shaders.from` with the run, for who has no Windows.
    #[cfg(windows)]
    #[test]
    #[ignore = "it writes them, by hand"]
    fn the_finished_shaders_written_anew() {
        let Some(to) = std::env::var_os("NOVA_PICTURES").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&to).unwrap();
        // This program lies somewhere below the folder in which cargo puts the examples.
        let me = std::env::current_exe().unwrap();
        let writes = me.ancestors().map(|it| it.join("examples/shaders.exe")).find(|it| it.is_file()).unwrap();
        let said = std::process::Command::new(writes).arg(to.join("shaders.bin")).output().unwrap();
        println!("{}{}", String::from_utf8_lossy(&said.stdout), String::from_utf8_lossy(&said.stderr));
        assert!(said.status.success());
    }

    #[cfg(windows)]
    #[test]
    fn only_the_same_bundle_and_compiler_skip_giving_in_one_version() {
        use std::fs;

        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        let mark = dir.join("brought");
        let compiler = super::compiler().unwrap();
        // A previous build of this version knew only the compiler.
        fs::write(&mark, &compiler).unwrap();
        assert!(super::give(dir));
        let name = dir
            .read_dir()
            .unwrap()
            .map(|it| it.unwrap().path())
            .find(|it| it.extension().is_some_and(|e| e == "dxbc"))
            .expect("a compiler alone cannot identify the bundle");
        let code = fs::read(&name).unwrap();
        let marker = |bytes: &[u8]| {
            let sum = bytes
                .iter()
                .fold(0xcbf2_9ce4_8422_2325_u64, |all, b| (all ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
            format!("{sum:016x}\n{compiler}")
        };
        let bytes = [&super::BROUGHT.concat()[..], super::KNOWN].concat();
        let current = marker(&bytes);
        assert_eq!(fs::read_to_string(&mark).unwrap(), current);
        fs::remove_file(&name).unwrap();
        assert!(super::give(dir));
        assert!(!name.exists(), "a warm start should leave the cache alone");

        // Same length, same compiler, same folder. Only the bundled bytes differ.
        let mut other = bytes.clone();
        other[bytes.len() / 2] ^= 1;
        let previous = marker(&other);
        assert_ne!(previous, current);
        for stale in [previous, format!("{current} changed compiler"), "broken".into()] {
            fs::write(&mark, stale).unwrap();
            assert!(super::give(dir));
            assert_eq!(fs::read_to_string(&mark).unwrap(), current);
            assert_eq!(fs::read(&name).unwrap(), code);
            fs::remove_file(&name).unwrap();
        }
    }

    /// Else every start from then on compiles it, for seconds.
    #[cfg(windows)]
    #[test]
    fn one_that_could_not_be_written_is_given_again() {
        let dir = tempfile::tempdir().unwrap();
        assert!(super::give(dir.path()));
        let name = dir
            .path()
            .read_dir()
            .unwrap()
            .map(|it| it.unwrap().path())
            .find(|it| it.extension().is_some_and(|e| e == "dxbc"))
            .unwrap();
        std::fs::remove_file(dir.path().join("brought")).unwrap();
        std::fs::remove_file(&name).unwrap();
        // A folder stands where the file should be.
        std::fs::create_dir(&name).unwrap();
        assert!(!super::give(dir.path()));
        std::fs::remove_dir(&name).unwrap();
        assert!(super::give(dir.path()));
        assert!(name.is_file());
    }

    #[test]
    fn this_version_the_last_other_one_and_the_marks_stay() {
        let root = std::env::temp_dir().join(format!("kit-shaders-{}", std::process::id()));
        for name in ["1.0", "1.1"] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            std::fs::write(root.join(name).join("a.mtlar"), "compiled").unwrap();
        }
        std::fs::write(root.join("0f.mtlar.mark"), "").unwrap();
        std::fs::write(root.join("drawn-1f"), "all").unwrap();
        keep(&root, "1.1");
        // The one that waits beside this one has made its own already.
        assert!(root.join("1.0").exists());
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::create_dir_all(root.join("1.2")).unwrap();
        std::fs::write(root.join("1.2/a.mtlar"), "compiled").unwrap();
        keep(&root, "1.1");
        let mut left: Vec<_> = root.read_dir().unwrap().map(|it| it.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["0f.mtlar.mark", "1.1", "1.2", "drawn-1f"]);
        assert!(root.join("1.1/a.mtlar").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
