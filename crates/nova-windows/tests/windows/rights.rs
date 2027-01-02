//! A program with admin rights is out of reach. Nobody gets such rights for a test, so it is turned round: the program is
//! a usual one, and the test looks at it as a process with less rights than usual.

use std::os::windows::ffi::OsStrExt;

use nova_windows::WindowId;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::System::SystemServices::SE_GROUP_INTEGRITY;
use windows::Win32::System::Threading::*;
use windows::core::{BOOL, HSTRING, PWSTR, w};

use crate::world::{Specimen, World, desktop, hidden};

const NAME: &str = "rights::a_program_with_more_rights_is_listed_and_not_lent";
const WHOSE: &str = "NOVA_BELOW";

#[test]
fn a_program_with_more_rights_is_listed_and_not_lent() {
    if let Some(window) = std::env::var_os(WHOSE) {
        let window = WindowId(window.to_str().unwrap().parse().unwrap());
        let w = World::new();
        let open = w.windows.open();
        let it = open.iter().find(|it| it.id == window).expect("the person sees that it is open");
        println!("{it:?}");
        assert!(it.no.is_some_and(|no| no.contains("runs as administrator")), "{it:?}");
        assert!(w.windows.lend(window).unwrap_err().contains("runs as administrator"));
        return;
    }
    if !hidden(NAME) {
        return;
    }
    let it = Specimen::new("old", &[]);
    assert_eq!(it_again_with_less_rights(it.hwnd.0 as usize), 0, "see above");
}

/// This test once more, for this window. Returns how it ended.
fn it_again_with_less_rights(window: usize) -> u32 {
    let mut line: Vec<u16> = std::env::current_exe().unwrap().as_os_str().encode_wide().collect();
    line.insert(0, u16::from(b'"'));
    line.extend(format!("\" {NAME} --exact --nocapture\0").encode_utf16());
    let mut place_name: Vec<u16> = format!("{}\0", desktop()).encode_utf16().collect();
    // SAFETY: rights of our own process and desktop, made smaller; every handle is given back.
    unsafe {
        // The desktop of these tests lets it in.
        let mut about = PSECURITY_DESCRIPTOR::default();
        let low = w!("S:(ML;;NW;;;LW)");
        ConvertStringSecurityDescriptorToSecurityDescriptorW(low, SDDL_REVISION_1, &mut about, None).unwrap();
        let (mut there, mut usual, mut list) = (BOOL(0), BOOL(0), std::ptr::null_mut());
        GetSecurityDescriptorSacl(about, &mut there, &mut list, &mut usual).unwrap();
        let place = OpenDesktopW(&HSTRING::from(desktop()), DESKTOP_CONTROL_FLAGS(0), false, 0x000c_0000).unwrap();
        let what = LABEL_SECURITY_INFORMATION;
        let set = SetSecurityInfo(HANDLE(place.0), SE_WINDOW_OBJECT, what, None, None, None, Some(list));
        assert!(set.is_ok(), "{set:?}");
        let _ = LocalFree(Some(HLOCAL(about.0)));

        let (mut mine, mut token, mut sid) = (HANDLE::default(), HANDLE::default(), PSID::default());
        OpenProcessToken(GetCurrentProcess(), TOKEN_ALL_ACCESS, &mut mine).unwrap();
        DuplicateTokenEx(mine, TOKEN_ALL_ACCESS, None, SecurityImpersonation, TokenPrimary, &mut token).unwrap();
        ConvertStringSidToSidW(w!("S-1-16-4096"), &mut sid).unwrap();
        let label =
            TOKEN_MANDATORY_LABEL { Label: SID_AND_ATTRIBUTES { Sid: sid, Attributes: SE_GROUP_INTEGRITY as u32 } };
        let size = size_of_val(&label) as u32 + GetLengthSid(sid);
        SetTokenInformation(token, TokenIntegrityLevel, (&raw const label).cast(), size).unwrap();

        std::env::set_var(WHOSE, window.to_string());
        let start = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(place_name.as_mut_ptr()),
            ..Default::default()
        };
        let mut process = PROCESS_INFORMATION::default();
        let line = Some(PWSTR(line.as_mut_ptr()));
        let none = Default::default();
        CreateProcessAsUserW(Some(token), None, line, None, None, true, none, None, None, &start, &mut process)
            .unwrap();
        std::env::remove_var(WHOSE);
        let mut code = 1;
        if WaitForSingleObject(process.hProcess, 30_000) == WAIT_OBJECT_0 {
            let _ = GetExitCodeProcess(process.hProcess, &mut code);
        } else {
            let _ = TerminateProcess(process.hProcess, 1);
        }
        for handle in [process.hProcess, process.hThread, mine, token] {
            let _ = CloseHandle(handle);
        }
        let _ = LocalFree(Some(HLOCAL(sid.0)));
        let _ = CloseDesktop(place);
        code
    }
}
