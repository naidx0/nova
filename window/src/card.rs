//! The driver of the graphics card is loaded once in a start and not twice.
//!
//! The kit opens a device on every card to look at it, lets all of them go, and then opens the best one. With the last
//! device of a card its driver goes, too, and loading it is most of what a start takes: 200 ms each time. While one is held
//! here from the first moment on, the kit's own take 20.

use std::fs::File;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_APPEND_ALIGNED_ELEMENT, D3D11_BIND_RENDER_TARGET, D3D11_CREATE_DEVICE_FLAG, D3D11_INPUT_ELEMENT_DESC,
    D3D11_INPUT_PER_INSTANCE_DATA, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_VIEWPORT, D3D11CreateDevice,
    ID3D11Device, ID3D11DeviceContext,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_FORMAT_R32G32B32A32_FLOAT, DXGI_FORMAT_R32G32B32A32_UINT, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIDevice, IDXGIFactory1};
use windows::Win32::System::Threading::{ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
use windows::core::{Interface, PCSTR};

use crate::brought::{One, unpacked};

enum Held {
    No,
    Yes(ID3D11Device),
    /// The first picture is there: one that comes later is not kept.
    Over,
}

static HELD: Mutex<Held> = Mutex::new(Held::No);

/// So many draw at once: the longest of them takes as long as all the others together.
const HANDS: usize = 3;
/// The person has just got a window, and it is not to stutter under their first letters.
const CALM: Duration = Duration::from_secs(10);
/// What the note says when nothing is left to do.
const ALL: &str = "all";
/// Whatever the driver does, the window comes.
const PATIENCE: Duration = Duration::from_secs(5);

/// The file that was opened and the window each have one waiter. Even on an early return, dropping the sender wakes it.
static DRAWS: Mutex<Option<mpsc::Receiver<()>>> = Mutex::new(None);

fn beside(work: impl FnOnce() + Send + 'static) {
    let (done, next) = mpsc::channel();
    let before = DRAWS.lock().unwrap_or_else(PoisonError::into_inner).replace(next);
    thread::spawn(move || {
        if let Some(ready) = before {
            let _ = ready.recv_timeout(PATIENCE);
            stencil_window::perf::launch_mark("dots");
        }
        work();
        drop(done);
    });
}

fn device() -> Option<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: the places for both live until the call returns.
    let made = unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_FLAG(0),
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    };
    made.ok()?;
    device.zip(context)
}

/// The first thing a window does. It waits for nothing, and without a card nothing is held.
pub fn hold() {
    // The driver reads its cache when the first device opens. Give the helper time to finish writing it.
    stencil_window::perf::launch_mark("main");
    beside(|| {
        crate::weighs::trial::at("before the held card");
        let Some((device, _)) = device() else { return crate::weighs::trial::at("no card to hold") };
        crate::weighs::trial::at("a card is held");
        stencil_window::perf::launch_mark("driver");
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(*held, Held::No) {
            *held = Held::Yes(device);
        }
    });
}

/// The driver of the card compiles a shader when something is drawn with it, and not before: 0.9 s at the first picture ever.
/// It keeps them by the name of the program. So another one of this name draws a dot with each, and ends: only then the
/// driver has let go of all of them. Whoever comes first starts it, the file that was opened or the window that it starts;
/// the other one waits. A note says that it is done, for this driver of this card. A program with another name would do it for
/// nobody.
///
/// Which card it is was written down last time, and a start goes by that: to ask Windows takes 100 ms when nothing of the driver
/// is loaded yet. Another card or a new driver has one start that is slow, and [`better`] sees it.
pub fn ready() {
    if !named() {
        return;
    }
    beside(|| {
        let known = last().and_then(|it| note_of(&it)).is_some_and(|it| it.exists());
        if known {
            return stencil_window::perf::launch_mark("card");
        }
        let card = card();
        let note = note_of(&card);
        stencil_window::perf::launch_mark("card");
        let Some(note) = note else { return };
        if note.exists() {
            return knows(&card);
        }
        let Ok(lock) = File::create(note.with_extension("lock")) else { return };
        if lock.lock().is_ok()
            && !note.exists()
            && let Ok(me) = std::env::current_exe()
        {
            let mut run = Command::new(me);
            run.args([nova_setup::SHADERS, "first"]).creation_flags(CREATE_NO_WINDOW.0 | ABOVE_NORMAL_PRIORITY_CLASS.0);
            let _ = nova_first::status(run.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()));
        }
    });
}

/// What this program brings for the card. Most new versions bring the same.
const BROUGHT: &[u8] = include_bytes!("shaders.bin");

/// How often Windows was asked for it.
#[cfg(test)]
static ASKED: AtomicUsize = AtomicUsize::new(0);

/// The card that the dots are drawn with, and the version of its driver. Empty when Windows does not say.
fn card() -> String {
    #[cfg(test)]
    ASKED.fetch_add(1, Ordering::Relaxed);
    #[cfg(test)]
    if let Ok(it) = std::env::var("NOVA_TEST_CARD") {
        return it;
    }
    static IS: OnceLock<String> = OnceLock::new();
    let ask = || -> windows::core::Result<String> {
        // SAFETY: plain questions, and what they are asked of lives until the end of the block.
        let (is, driver) = unsafe {
            // The first one is the one that `device` opens.
            let card = CreateDXGIFactory1::<IDXGIFactory1>()?.EnumAdapters1(0)?;
            (card.GetDesc1()?, card.CheckInterfaceSupport(&IDXGIDevice::IID)?)
        };
        Ok(format!("{:x} {:x} {:x} {:x} {driver:x}", is.VendorId, is.DeviceId, is.SubSysId, is.Revision))
    };
    IS.get_or_init(|| ask().unwrap_or_default()).clone()
}

/// Where it stands which card that was. The name begins as the notes do, which every version leaves there.
fn told() -> Option<PathBuf> {
    Some(crate::start::shaders()?.join("drawn-by"))
}

/// The card of last time. What is broken names one without a note, and is as good as none.
fn last() -> Option<String> {
    std::fs::read_to_string(told()?).ok().filter(|it| !it.is_empty())
}

fn knows(card: &str) {
    // Without it the next start asks again.
    let _ = told().map(|it| std::fs::write(it, card));
}

/// It goes by the shaders and not by the version: the driver keeps them from one to the next. And by the driver: a new one
/// begins with none.
fn note_of(card: &str) -> Option<PathBuf> {
    let folder = crate::start::shaders()?;
    std::fs::create_dir_all(&folder).ok()?;
    let of = BROUGHT.iter().chain(card.as_bytes());
    let sum = of.fold(0xcbf2_9ce4_8422_2325_u64, |all, b| (all ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3));
    Some(folder.join(format!("drawn-{sum:016x}")))
}

fn note() -> Option<PathBuf> {
    note_of(&card())
}

/// Whether the driver has them already, and with `all` in their best form.
fn has(all: bool) -> bool {
    note().and_then(|it| std::fs::read_to_string(it).ok()).is_some_and(|it| !all || it == ALL)
}

/// A dot with each shader of the first picture, on more than one thread; with `all`, also with the others.
///
/// The driver compiles twice: at once, and then better, for which it needs 0.3 s more. What is cut off there it does at a later
/// start, and that one waits. So whoever has the time lets go of the devices, which waits for it. Else this program ends here,
/// and [`better`] does it again when the window is there.
///
/// False: another version has done it. An update waited for it each time, 0.5 s, and 5 s beside a build.
pub fn draws(all: bool) -> bool {
    if has(all) {
        return false;
    }
    // The driver starts its own threads below everything else on the computer, one for each core and more for each shader, and
    // waits for them. Beside a busy build they had no turn for 20 s.
    thread::spawn(|| {
        loop {
            nova_first::lifts();
            // A look at a hundred threads takes 0.1 ms.
            thread::sleep(Duration::from_millis(25));
        }
    });
    dots(all);
    // The last ones, too: this program ends now, and Windows ends none before each of its threads has run.
    nova_first::lifts();
    true
}

fn dots(all: bool) {
    let brought = unpacked(BROUGHT).unwrap_or_default();
    let wanted = brought.iter().filter(|it| it.is_first() || all && it.colours());
    let mut pairs: Vec<_> = wanted.filter_map(|it| Some((it.partner(&brought)?, it))).collect();
    // The longest first.
    pairs.sort_by_key(|(_, it)| std::cmp::Reverse(it.code.len()));
    let next = AtomicUsize::new(0);
    thread::scope(|scope| {
        for _ in 0..if all { 1 } else { HANDS } {
            scope.spawn(|| {
                let on = device()?;
                draw(&on.0, &on.1, &pairs, &next);
                if !all {
                    std::mem::forget(on);
                }
                Some(())
            });
        }
    });
    let card = card();
    if note_of(&card).is_some_and(|it| std::fs::write(it, if all { ALL } else { "" }).is_ok()) {
        knows(&card);
    }
}

/// The first picture is there. What was only done quickly, or not at all because it is another card now, is done well, behind
/// everything else and once.
fn better() {
    if named()
        && lacks()
        && let Ok(me) = std::env::current_exe()
    {
        let mut run = Command::new(me);
        run.arg(nova_setup::SHADERS).creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0);
        run.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let _ = nova_first::alone(|| run.spawn());
    }
}

/// Whether something is left to do for the card that is there now. Here Windows is asked for it.
fn lacks() -> bool {
    let card = card();
    if has(false) && last().is_none_or(|it| it != card) {
        knows(&card);
    }
    !has(true)
}

/// Whether this is the program whose name the driver will go by.
fn named() -> bool {
    std::env::current_exe().is_ok_and(|it| it.file_name().is_some_and(|it| it == nova_setup::PROGRAM))
}

/// The kit must create its shaders after the driver has finished them. Waiting at the first draw is too late.
pub fn drawn() {
    let pending = DRAWS.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(ready) = pending {
        let _ = ready.recv_timeout(PATIENCE);
    }
}

/// A dot with each one that nobody else has taken yet. One that does not work is left to the kit.
fn draw(
    device: &ID3D11Device,
    context: &ID3D11DeviceContext,
    pairs: &[(&One, &One)],
    next: &AtomicUsize,
) -> Option<()> {
    let one = DXGI_SAMPLE_DESC { Count: 1, Quality: 0 };
    let paper = D3D11_TEXTURE2D_DESC {
        Width: 1,
        Height: 1,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: one,
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..Default::default()
    };
    let (mut texture, mut target) = (None, None);
    // SAFETY: all of it belongs to this device and this thread, and the places for the answers live as long as the calls.
    unsafe {
        device.CreateTexture2D(&paper, None, Some(&mut texture)).ok()?;
        device.CreateRenderTargetView(&texture?, None, Some(&mut target)).ok()?;
        context.OMSetRenderTargets(Some(&[target]), None);
        context.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: 1.0,
            Height: 1.0,
            MaxDepth: 1.0,
            ..Default::default()
        }]));
        context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
    }
    while let Some((corners, colours)) = pairs.get(next.fetch_add(1, Ordering::Relaxed)) {
        dot(device, context, corners, colours);
    }
    Some(())
}

fn dot(device: &ID3D11Device, context: &ID3D11DeviceContext, corners: &One, colours: &One) -> Option<()> {
    let values = corners.values(false);
    let names: Vec<_> = values.iter().map(|it| format!("{}\0", it.name)).collect();
    let of_ours = values.iter().zip(&names).filter(|(it, _)| !it.system);
    let given = of_ours.map(|(it, name)| D3D11_INPUT_ELEMENT_DESC {
        SemanticName: PCSTR(name.as_ptr()),
        SemanticIndex: it.index,
        Format: if it.float { DXGI_FORMAT_R32G32B32A32_FLOAT } else { DXGI_FORMAT_R32G32B32A32_UINT },
        AlignedByteOffset: D3D11_APPEND_ALIGNED_ELEMENT,
        InputSlotClass: D3D11_INPUT_PER_INSTANCE_DATA,
        InstanceDataStepRate: 1,
        ..Default::default()
    });
    let given: Vec<_> = given.collect();
    let (mut vertex, mut pixel, mut layout) = (None, None, None);
    // SAFETY: as above; `names` outlives the layout that is made of it. Buffers that are not there read as zero.
    unsafe {
        device.CreateVertexShader(&corners.code, None, Some(&mut vertex)).ok()?;
        device.CreatePixelShader(&colours.code, None, Some(&mut pixel)).ok()?;
        device.CreateInputLayout(&given, &corners.code, Some(&mut layout)).ok()?;
        context.IASetInputLayout(layout.as_ref());
        context.VSSetShader(vertex.as_ref(), None);
        context.PSSetShader(pixel.as_ref(), None);
        context.DrawInstanced(3, 1, 0, 0);
        context.Flush();
    }
    Some(())
}

/// The kit has its own now. Not on the thread that draws: the driver takes 10 ms to let go.
pub fn let_go() {
    let was = std::mem::replace(&mut *HELD.lock().unwrap_or_else(PoisonError::into_inner), Held::Over);
    if let Held::Yes(device) = was {
        thread::spawn(move || {
            drop(device);
            thread::sleep(CALM);
            better();
        });
    }
}

#[test]
fn it_is_held_until_the_first_picture_and_not_after_it() {
    let held = || matches!(*HELD.lock().unwrap(), Held::Yes(_));
    hold();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !held() {
        assert!(std::time::Instant::now() < until, "nothing is held");
        thread::sleep(std::time::Duration::from_millis(5));
    }
    let_go();
    assert!(!held());
    // One that was still on its way does not stay for good.
    hold();
    thread::sleep(std::time::Duration::from_millis(1500));
    assert!(!held());
}

/// An update has the same shaders as a rule, and somebody waits. What was only done quickly is still done well later.
#[test]
fn what_one_version_has_drawn_the_next_does_not_draw_again() {
    const HERE: &str = "NOVA_TEST_DRAWN";
    if std::env::var_os(HERE).is_some() {
        let note = note().unwrap();
        assert!(!note.to_string_lossy().contains(env!("CARGO_PKG_VERSION")), "{}", note.display());
        return assert_eq!(
            [draws(false), draws(false), draws(true), draws(true), draws(false)],
            [true, false, true, false, false]
        );
    }
    let folder = tempfile::tempdir().unwrap();
    let mut run = Command::new(std::env::current_exe().unwrap());
    run.args(["--exact", "card::what_one_version_has_drawn_the_next_does_not_draw_again"])
        .creation_flags(CREATE_NO_WINDOW.0);
    assert!(run.env(HERE, "1").env("LOCALAPPDATA", folder.path()).status().unwrap().success());
}

/// A new driver knows none of them. The note of the old one said that all is done, and the window waited for each again.
#[test]
fn a_new_driver_and_another_card_have_them_drawn_anew() {
    const HERE: &str = "NOVA_TEST_NEW_DRIVER";
    if std::env::var_os(HERE).is_some() {
        let with = |card: &str| {
            // SAFETY: this program has one test, and nothing else reads what is set.
            unsafe { std::env::set_var("NOVA_TEST_CARD", card) };
            draws(false)
        };
        let drawn = ["one 1.0", "one 1.0", "one 1.1", "one 1.1", "two 1.1", "one 1.0"].map(with);
        return assert_eq!(drawn, [true, false, true, false, true, false]);
    }
    let folder = tempfile::tempdir().unwrap();
    let mut run = Command::new(std::env::current_exe().unwrap());
    run.args(["--exact", "card::a_new_driver_and_another_card_have_them_drawn_anew"])
        .creation_flags(CREATE_NO_WINDOW.0);
    assert!(run.env(HERE, "1").env("LOCALAPPDATA", folder.path()).status().unwrap().success());
}

#[test]
fn windows_says_which_card_and_which_driver_it_is() {
    let is = card();
    assert!(is.split(' ').count() >= 5 && !is.ends_with(" 0"), "{is:?}");
    assert_eq!(is, card());
}

/// One core, and somebody else at work on it: what stands lowest there gets no turn for seconds. No time is measured: the one
/// that leaves them low begins first, and still waits when the other has ended.
#[test]
fn it_draws_and_ends_while_one_that_leaves_them_low_still_waits() {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThread, GetThreadPriority, SetProcessAffinityMask, SetThreadAffinityMask,
        SetThreadPriority, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_IDLE,
    };
    const HERE: &str = "NOVA_TEST_ONE_CORE";
    const LOW: &str = "NOVA_TEST_LOW";
    if let Ok(how) = std::env::var(HERE) {
        // SAFETY: this program, which needs no handle of its own.
        unsafe { SetProcessAffinityMask(GetCurrentProcess(), 1) }.unwrap();
        // As a driver does it. What stands in for a card that is not there starts no such thread. A thread that has no
        // turn is given a moment every few seconds, and it takes many of these.
        let low = thread::spawn(|| {
            // The word that it stands lowest from now on. Behind the next line it would wait for seconds to say it.
            File::create(std::env::var_os(LOW).unwrap()).unwrap();
            // SAFETY: as above, this thread.
            unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_IDLE) }.unwrap();
            while stencil_window::perf::thread_cpu_ms() < 300.0 {
                std::hint::spin_loop();
            }
        });
        if how == "leaves" {
            dots(false);
            return low.join().unwrap();
        }
        let _ = std::fs::remove_file(note().unwrap());
        assert!(draws(false));
        low.join().unwrap();
        return assert_eq!(nova_first::lifts(), 0, "some still stand lowest");
    }
    // SAFETY: as above, this thread.
    let raised = thread::spawn(|| unsafe {
        let me = GetCurrentThread();
        SetThreadPriority(me, THREAD_PRIORITY_HIGHEST).is_ok() && GetThreadPriority(me) == THREAD_PRIORITY_HIGHEST.0
    });
    if !raised.join().unwrap() {
        // Our own builds run in a job like that. `tools/turn.py screen` runs this without one.
        return println!("NOT CHECKED: whoever started this lets nothing in it stand higher");
    }
    let folder = tempfile::tempdir().unwrap();
    let run = |how| {
        let me = std::env::current_exe().unwrap();
        let mut run = Command::new(me);
        run.args(["--exact", "card::it_draws_and_ends_while_one_that_leaves_them_low_still_waits"]);
        run.env(HERE, how)
            .env(LOW, folder.path().join(how))
            .env("LOCALAPPDATA", folder.path())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    };
    // The driver keeps what it compiled, so that only the waiting is left.
    assert!(run("lifts").wait().unwrap().success());
    let over = std::sync::atomic::AtomicBool::new(false);
    let (ended, other) = thread::scope(|scope| {
        scope.spawn(|| {
            // SAFETY: as above.
            unsafe { SetThreadAffinityMask(GetCurrentThread(), 1) };
            while !over.load(Ordering::Relaxed) {
                std::hint::spin_loop();
            }
        });
        let mut leaves = run("leaves");
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while !folder.path().join("leaves").exists() && std::time::Instant::now() < until {
            thread::sleep(Duration::from_millis(5));
        }
        let ended = run("lifts").wait();
        let other = leaves.try_wait();
        over.store(true, Ordering::Relaxed);
        let _ = (leaves.kill(), leaves.wait());
        (ended, other)
    });
    assert!(ended.unwrap().success());
    assert!(folder.path().join("leaves").exists(), "nothing stood lowest in the other one");
    assert!(other.unwrap().is_none(), "the other one had its turn as well");
}

/// The line for it is in `build.rs`. Without it the window holds 12 MB more.
#[test]
fn the_program_runs_on_the_newer_heap() {
    use windows::Win32::System::Memory::GetProcessHeap;
    // SAFETY: the heap of the program is there as long as it runs, and its mark lies in its first bytes.
    let mark = unsafe { GetProcessHeap().unwrap().0.cast::<u32>().add(4).read() };
    assert_eq!(mark, 0xddee_ddee);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kit_gets_the_first_shaders_before_it_opens_its_device() {
        if !named() {
            let room = tempfile::tempdir().unwrap();
            let me = room.path().join(nova_setup::PROGRAM);
            std::fs::copy(std::env::current_exe().unwrap(), &me).unwrap();
            let mut run = Command::new(me);
            run.args(["--exact", "card::tests::the_kit_gets_the_first_shaders_before_it_opens_its_device"]);
            return assert!(run.env("LOCALAPPDATA", room.path()).status().unwrap().success());
        }
        assert!(!has(true));
        beside(|| assert!(draws(false)));
        hold();
        crate::start::gpu();
        assert!(DRAWS.lock().unwrap().is_none(), "the kit would compile the same shaders again");
        assert!(matches!(*HELD.lock().unwrap(), Held::Yes(_)), "the driver would be loaded again");
        assert!(has(false), "the first shaders are still missing");
        assert!(!has(true), "the other shaders still have to be drawn");
    }

    /// The driver goes by the name of the program, so this runs again under the right one. True in there.
    fn alone(test: &str) -> bool {
        if named() {
            return true;
        }
        let room = tempfile::tempdir().unwrap();
        let me = room.path().join(nova_setup::PROGRAM);
        std::fs::copy(std::env::current_exe().unwrap(), &me).unwrap();
        let mut run = Command::new(me);
        run.args(["--exact", &format!("card::tests::{test}")]).creation_flags(CREATE_NO_WINDOW.0);
        assert!(run.env("LOCALAPPDATA", room.path()).env("NOVA_TEST_CARD", "one 1.0").status().unwrap().success());
        false
    }

    fn is_now(card: &str) {
        // SAFETY: this program has one test, and nothing else reads what is set.
        unsafe { std::env::set_var("NOVA_TEST_CARD", card) };
    }

    /// Everything is drawn for the card that is there now. A driver has nothing to do with it.
    fn all_is_drawn() {
        std::fs::write(note().unwrap(), ALL).unwrap();
    }

    /// A start until the kit opens its device. How often it asked which card it is.
    fn starts() -> usize {
        ASKED.store(0, Ordering::Relaxed);
        ready();
        hold();
        drawn();
        ASKED.load(Ordering::Relaxed)
    }

    /// Asking loads the driver: 100 ms at a cold start with a real card, and the answer was the one of last time.
    #[test]
    fn a_start_does_not_ask_which_card_it_is_when_the_last_one_knew_it() {
        if alone("a_start_does_not_ask_which_card_it_is_when_the_last_one_knew_it") {
            all_is_drawn();
            assert_eq!(starts(), 1, "nobody knows it yet");
            assert_eq!([starts(), starts()], [0, 0], "asked before the first picture");
        }
    }

    /// One start goes by the old one. After its first picture somebody sees it, and the next start knows the new one.
    #[test]
    fn another_card_or_a_new_driver_is_seen_after_the_first_picture() {
        if alone("another_card_or_a_new_driver_is_seen_after_the_first_picture") {
            all_is_drawn();
            starts();
            assert!(!lacks(), "nothing is left to do");
            is_now("one 1.1");
            assert_eq!(starts(), 0, "asked before the first picture");
            assert!(lacks(), "the new driver has none of them");
            assert!(draws(true) && !lacks());
            assert_eq!(starts(), 0, "it is known now");
            // The one before is there again, and has them all.
            is_now("one 1.0");
            assert_eq!((starts(), lacks()), (0, false));
            let known = std::fs::read_to_string(crate::start::shaders().unwrap().join("drawn-by"));
            assert_eq!(known.unwrap(), "one 1.0");
        }
    }

    /// A start as the very first one, and the next one knows it.
    #[test]
    fn what_cannot_be_read_is_asked_again_and_written_anew() {
        if alone("what_cannot_be_read_is_asked_again_and_written_anew") {
            all_is_drawn();
            starts();
            let file = crate::start::shaders().unwrap().join("drawn-by");
            for broken in [&b""[..], b"one", b"one 1.0 and more", b"\xff\xfe\x00"] {
                std::fs::write(&file, broken).unwrap();
                assert_eq!([starts(), starts()], [1, 0], "{broken:?}");
            }
            std::fs::remove_file(&file).unwrap();
            assert_eq!([starts(), starts()], [1, 0], "none");
        }
    }
}
