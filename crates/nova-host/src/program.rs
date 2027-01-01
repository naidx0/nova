use crate::{
    Options, SystemKeys,
    decisions::{GitHub, Pages},
    run_at,
};
use std::{path::PathBuf, process::ExitCode, sync::Arc};

/// The host as a program: `<folder> [--pretend] [--quick]`. Runs until it is ended, or says why it cannot.
///
/// It has every agent that Nova knows. With `--pretend` nothing in it is the person's, and it has only one agent, that
/// costs nothing and does what the message says (see `pretend.rs`); that one notes everything it is told in
/// `<folder>/pretend.log`. What it knows of GitHub is what `<folder>/gh.json` says, and `<folder>/clock` says by how many
/// milliseconds its clock is ahead. In the program that people get there is no such agent, and `--pretend` has none at all.
/// No service, sign-in, mailbox or skill is reached then that is not on this computer.
///
/// The same program started with `mcp <folder>` gives an agent Nova's own tools, and with `pretend-server` it is a server
/// of somebody else (see `pretend_server.rs`).
pub fn program(args: impl Iterator<Item = String>) -> ExitCode {
    program_with_door(args, |_, _| None)
}

/// Like `program`, with another door provided by the application.
pub fn program_with_door(
    args: impl Iterator<Item = String>,
    door: impl FnOnce(&std::path::Path, bool) -> Option<Box<dyn nova_link::Door>>,
) -> ExitCode {
    program_with(args, door, None)
}

/// The same, and with what brings this computer to the newest Nova.
pub fn program_with(
    args: impl Iterator<Item = String>,
    door: impl FnOnce(&std::path::Path, bool) -> Option<Box<dyn nova_link::Door>>,
    newest: Option<crate::Brings>,
) -> ExitCode {
    let args: Vec<String> = args.collect();
    #[cfg(feature = "pretend")]
    if args.first().is_some_and(|word| word == "pretend-server") {
        crate::pretend_server::run(&args[1..]);
        return ExitCode::SUCCESS;
    }
    #[cfg(feature = "pretend")]
    if let [word, folder, begins] = &args[..]
        && word == crate::pretend::NEWEST
    {
        crate::pretend::newest(folder.as_ref(), begins == "true");
        return ExitCode::SUCCESS;
    }
    let Some(folder) = args.first().filter(|a| !a.starts_with("--")).map(PathBuf::from) else {
        eprintln!("host <folder>");
        return ExitCode::FAILURE;
    };
    #[cfg(unix)]
    room_for_files();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    if has(CHECK) {
        return match could_open(&folder) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                eprintln!("{why}");
                ExitCode::FAILURE
            }
        };
    }
    let pretend = has("--pretend");
    // This very program again: the caller must know `mcp`, as `nova` and `nova-host` do.
    // With `--first=<word>` it is told that before: a program of tests has to know which of its tests that is.
    let first = args.iter().filter_map(|a| a.strip_prefix("--first=")).map(String::from);
    let words = first.chain(["mcp".into(), folder.display().to_string()]).collect();
    let tools = std::env::current_exe().ok().map(|me| (me, words));
    let mut options = Options {
        folder,
        name: computer(),
        agents: vec![],
        limits: Default::default(),
        tools,
        outside: vec![],
        keys: None,
    };
    options.limits.newest = newest;
    if pretend {
        nova_mcp::client::pretends();
    } else {
        options.agents = nova_agents::agents(vec![]);
        let walk = std::env::var_os("NOVA_SETUP_TRY").is_some();
        options.limits.awake = Some(&crate::ThisComputer);
        options.limits.short = crate::load::short;
        options.limits.renews = crate::Renews::unless_tried(cfg!(debug_assertions), walk);
        options.limits.prices = options.limits.renews.is_some().then_some(crate::logs::prices::LIST);
        options.outside = vec![Arc::new(GitHub::here(&options.folder)), Arc::new(Pages::default())];
        options.keys = Some(Arc::new(SystemKeys::new(&options.folder)));
    }
    #[cfg(feature = "pretend")]
    if pretend {
        // What a test types into a shell does not belong into the history of the person.
        // SAFETY: nothing else runs in this program yet.
        unsafe { std::env::set_var("HISTFILE", "") };
        crate::pretend::fill(&mut options, has("--quick"));
    }
    nova_first::brings();
    let done = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .on_thread_start(nova_first::brings)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
        .and_then(|runtime| {
            let done = runtime.block_on(async {
                let other = door(&options.folder, pretend);
                run_at(options, other, pretend).await
            });
            // Somebody waits for the folder, and nothing that still runs here writes into it.
            runtime.shutdown_background();
            #[cfg(windows)]
            nova_agents::runs::leaves();
            done
        });
    if let Err(words) = done {
        eprintln!("{words}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// With this after the folder it only says whether it can open the work there, and leaves it as it is.
pub const CHECK: &str = "--check";

fn could_open(folder: &std::path::Path) -> Result<(), String> {
    // For this person alone, as the work is.
    let room = std::env::temp_dir().join(format!("nova-check-{}", std::process::id()));
    #[cfg(windows)]
    let made = std::fs::DirBuilder::new();
    #[cfg(unix)]
    let made = {
        let mut made = std::fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
        made
    };
    made.create(&room).map_err(|e| e.to_string())?;
    let could = nova_store::Store::could_open(&folder.join("nova.db"), &room).map_err(|e| e.to_string());
    let _ = std::fs::remove_dir_all(room);
    could
}

/// What this computer is called, so that a window with several of them can tell them apart.
fn computer() -> String {
    #[cfg(not(windows))]
    let asked = || {
        // A Mac has a name that its person gave it, "MacBook Pro", and one that is made of it for the network.
        let own = says("scutil", &["--get", "ComputerName"]).filter(|_| cfg!(target_os = "macos"));
        own.or_else(|| says("hostname", &[]))
    };
    // COMPUTERNAME is the one for old programs: 15 letters at most, and not always the one a person sees.
    #[cfg(windows)]
    let asked = || {
        use windows_sys::Win32::System::SystemInformation::{ComputerNamePhysicalDnsHostname, GetComputerNameExW};
        let mut name = [0u16; 256];
        let mut long = name.len() as u32;
        // SAFETY: it writes at most as many letters as `long` says there is room for.
        let done = unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, name.as_mut_ptr(), &mut long) };
        (done != 0).then(|| name.get(..long as usize).map(String::from_utf16_lossy)).flatten()
    };
    let name = asked().unwrap_or_default();
    match name.trim().trim_end_matches(".local") {
        "" => "This computer".into(),
        name => name.into(),
    }
}

#[cfg(not(windows))]
fn says(program: &str, words: &[&str]) -> Option<String> {
    let out = nova_first::output(std::process::Command::new(program).args(words)).ok()?;
    String::from_utf8(out.stdout).ok().filter(|it| !it.trim().is_empty())
}

/// It is one with a lid: its battery, or what its maker says that it is.
pub(crate) fn laptop() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{
            POWER_PLATFORM_ROLE_V2, PlatformRoleMobile, PlatformRoleSlate, PowerDeterminePlatformRoleEx,
        };
        // SAFETY: it only gives a number.
        let role = unsafe { PowerDeterminePlatformRoleEx(POWER_PLATFORM_ROLE_V2) };
        role == PlatformRoleMobile || role == PlatformRoleSlate
    }
    #[cfg(target_os = "macos")]
    return says("pmset", &["-g", "batt"]).is_some_and(|it| it.contains("InternalBattery"));
    // The numbers of its case: portable, laptop, notebook, small notebook, one whose screen turns or comes off.
    #[cfg(not(any(windows, target_os = "macos")))]
    std::fs::read_to_string("/sys/class/dmi/id/chassis_type")
        .is_ok_and(|it| ["8", "9", "10", "14", "31", "32"].contains(&it.trim()))
}

/// What kind of computer it is, if its maker says that. Only that leaves this function: what the system says beside it, as
/// its serial number, is let go here.
pub(crate) fn made() -> Option<nova_model::computer::Kind> {
    use nova_model::computer;
    #[cfg(target_os = "macos")]
    return computer::by_maker(product(&says("ioreg", &["-p", "IODeviceTree", "-n", "product", "-r", "-d1"])?)?);
    // One with a lid is one, whatever its case is called.
    #[cfg(not(target_os = "macos"))]
    return if laptop() { None } else { computer::by_case(case()?) };
}

/// `"product-name" = <"Mac mini (2024)">`
#[cfg(any(target_os = "macos", test))]
fn product(said: &str) -> Option<&str> {
    let line =
        said.lines().find_map(|it| it.trim().trim_start_matches([' ', '|']).strip_prefix("\"product-name\" = "))?;
    Some(line.trim_matches(['<', '>', '"']))
}

#[cfg(windows)]
fn case() -> Option<u8> {
    use windows_sys::Win32::System::SystemInformation::{GetSystemFirmwareTable, RSMB};
    // SAFETY: without room it only says how much it needs, and then it writes at most as much as there is.
    let table = unsafe {
        let long = GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0);
        let mut table = vec![0u8; long as usize];
        let wrote = GetSystemFirmwareTable(RSMB, 0, table.as_mut_ptr(), long);
        table.truncate(wrote.min(long) as usize);
        table
    };
    // Four bytes of versions and four of how long it is stand before it.
    case_in(table.get(8..)?)
}

#[cfg(not(any(windows, target_os = "macos")))]
fn case() -> Option<u8> {
    std::fs::read_to_string("/sys/class/dmi/id/chassis_type").ok()?.trim().parse().ok()
}

/// The number of the case in the table of the board: parts, each with its kind, how long it is, and its words behind it,
/// which end with two zeros.
#[cfg(any(windows, test))]
fn case_in(mut table: &[u8]) -> Option<u8> {
    while let [kind, long, ..] = *table {
        if kind == 3 {
            // The highest bit says whether it has a lock.
            return table.get(5).map(|it| it & 0x7f);
        }
        let words = table.get(usize::from(long).max(4)..)?;
        table = &words[words.windows(2).position(|it| it == [0, 0])? + 2..];
    }
    None
}

/// A Mac lets a program that is opened from its folder have 256 files, and every agent, terminal and window takes some.
/// This is the most that it gives without being asked by an administrator. What the engine starts has the same.
#[cfg(unix)]
fn room_for_files() {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let it = getrlimit(Resource::Nofile);
    let most = it.maximum.map_or(10_240, |most| most.min(10_240));
    if it.current.is_some_and(|now| now < most) {
        let _ = setrlimit(Resource::Nofile, Rlimit { current: Some(most), maximum: it.maximum });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_says_what_kind_it_is_and_nothing_else_of_what_its_maker_says() {
        let said = "+-o product  <class IOService, id 0x1>\n    {\n      \"serial\" = <\"NOT THIS\">\n      \"product-name\" = <\"Mac mini (2024)\">\n    }\n";
        assert_eq!(product(said), Some("Mac mini (2024)"));
        assert_eq!(product("\"serial\" = <\"NOT THIS\">"), None);
        // Two parts with words, one without any, then the case of a tower that has a lock.
        let table = [
            &[0, 5, 0, 0, 1][..],
            b"Maker\0Date\0\0",
            &[1, 4, 1, 0],
            &[0, 0],
            &[3, 9, 2, 0, 1, 0x87, 0, 0, 0],
            b"Case\0\0",
        ]
        .concat();
        assert_eq!(case_in(&table), Some(7));
        // One that ends too early says nothing.
        assert_eq!((case_in(&table[..12]), case_in(&[]), case_in(&[3, 9, 2])), (None, None, None));
    }

    #[test]
    fn a_computer_says_its_own_name() {
        let name = computer();
        assert!(!name.is_empty() && name != "This computer" && name.trim() == name, "{name}");
        // All of it: what Windows keeps for old programs ends after 15 letters, and can be another one.
        let mut asks = std::process::Command::new(if cfg!(target_os = "macos") { "scutil" } else { "hostname" });
        if cfg!(target_os = "macos") {
            asks.args(["--get", "ComputerName"]);
        }
        let said = asks.output().expect("its name").stdout;
        let said = String::from_utf8_lossy(&said);
        assert!(name.eq_ignore_ascii_case(said.trim().trim_end_matches(".local")), "{name}, but it is called {said}");
    }

    #[test]
    fn the_program_gives_the_extra_door_its_folder_and_pretend_flag() {
        // An occupied path ends the program without leaving a host running.
        let file = tempfile::NamedTempFile::new().expect("occupied path");
        let args = [file.path().display().to_string(), "--pretend".into()];
        let mut called = false;
        let result = program_with_door(args.into_iter(), |path, pretend| {
            assert_eq!(path, file.path());
            assert!(pretend);
            called = true;
            None
        });
        assert_eq!(result, ExitCode::FAILURE);
        assert!(called);
    }
}
