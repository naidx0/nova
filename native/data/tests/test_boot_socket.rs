//! 1170: a test boot under a normal temp root keeps its approvals socket. `Paths::under` put the store and the data
//! folder under the same long test root, so on macOS (104-byte sun_path) both socket paths were refused and agents
//! could not ask for approval in any test boot.
#![cfg(unix)]

/// The socket a boot serves, once a client reaches it (bounded); `None` when nothing ever answers there.
fn served(sock: &std::path::Path) -> Option<std::path::PathBuf> {
    (0..100)
        .find(|_| {
            let ok = std::os::unix::net::UnixStream::connect(sock).is_ok();
            if !ok {
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            ok
        })
        .map(|_| sock.to_path_buf())
}

/// Through the test boot (`testing::boot_temp`: `Paths::under` a TestDir, in-memory peers, no seqd), so the boot
/// never reaches the OS credential store, the person's home or a real seqd.
#[test]
fn a_paths_under_tempdir_boot_gets_a_working_approvals_socket() {
    let b = nova_data::testing::boot_temp(&format!("boot-socket-{}", std::process::id()));
    let sock = b.api.socket.clone();
    assert_eq!(served(&sock), Some(sock.clone()), "a client connects to the approvals socket at {}", sock.display());
    assert!(
        sock.starts_with(&b.paths.data) || sock.starts_with(&b.paths.store),
        "{} is in the boot's own data or store folder",
        sock.display()
    );
}
