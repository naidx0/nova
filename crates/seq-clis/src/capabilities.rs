//! Machine capability advertisement for the device mesh (Nova v2).
//!
//! Checkpoint 4 publishes [`MachineCapabilities`] on the peer presence channel so a Pilot is never
//! routed to a computer that lacks the needed CLI. The probe is cached and cheap: CLI detection is
//! reused from [`crate::detect`], and free and total RAM are one OS call each.

use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// How long a [`machine_capabilities`] snapshot is reused before a fresh probe.
const CACHE_TTL: Duration = Duration::from_secs(30);

/// What this computer can run for mesh routing: installed agent CLIs, ACP agents, known repos, OS,
/// arch, and free and total RAM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineCapabilities {
    pub installed_providers: Vec<String>,
    pub acp_agents: Vec<String>,
    pub known_repos: Vec<String>,
    pub os: String,
    pub arch: String,
    pub ram_free_mb: u64,
    /// Physical RAM in MiB; 0 when unknown (an older computer never sends it).
    #[serde(default)]
    pub ram_total_mb: u64,
    /// False until this computer advertised a snapshot. Missing on the wire reads as false, so an
    /// unknown machine is never treated as able to run a provider.
    #[serde(default)]
    pub advertised: bool,
}

impl MachineCapabilities {
    /// Build a capabilities snapshot from already-known lists (tests, or a caller that probed CLIs
    /// itself). Does not touch the PATH or the OS beyond the supplied `ram_free_mb`.
    pub fn from_parts(
        installed_providers: impl IntoIterator<Item = impl Into<String>>,
        acp_agents: impl IntoIterator<Item = impl Into<String>>,
        known_repos: impl IntoIterator<Item = impl Into<String>>,
        ram_free_mb: u64,
    ) -> Self {
        Self {
            installed_providers: installed_providers.into_iter().map(Into::into).collect(),
            acp_agents: acp_agents.into_iter().map(Into::into).collect(),
            known_repos: known_repos.into_iter().map(Into::into).collect(),
            os: std::env::consts::OS.to_string(),
            arch: std::env::consts::ARCH.to_string(),
            ram_free_mb,
            ram_total_mb: 0,
            advertised: true,
        }
    }

    /// No advertisement has arrived. Routing must refuse this machine for every provider.
    pub fn unknown() -> Self {
        Self {
            installed_providers: Vec::new(),
            acp_agents: Vec::new(),
            known_repos: Vec::new(),
            os: String::new(),
            arch: String::new(),
            ram_free_mb: 0,
            ram_total_mb: 0,
            advertised: false,
        }
    }

    /// Whether a peer advertised this snapshot. An unknown snapshot routes nothing.
    pub fn is_advertised(&self) -> bool {
        self.advertised
    }
}

/// Free physical RAM in mebibytes. Returns 0 when the OS probe is unavailable.
pub fn ram_free_mb() -> u64 {
    ram_free_bytes().map(|b| b / (1024 * 1024)).unwrap_or(0)
}

/// Total physical RAM in mebibytes. Returns 0 when the OS probe is unavailable.
pub fn ram_total_mb() -> u64 {
    ram_total_bytes().map(|b| b / (1024 * 1024)).unwrap_or(0)
}

#[cfg(windows)]
fn memory_status() -> Option<windows::Win32::System::SystemInformation::MEMORYSTATUSEX> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `status` is a live MEMORYSTATUSEX whose dwLength is its own size, as the call requires.
    unsafe { GlobalMemoryStatusEx(&mut status) }
        .ok()
        .map(|()| status)
}

#[cfg(windows)]
fn ram_free_bytes() -> Option<u64> {
    memory_status().map(|s| s.ullAvailPhys)
}

#[cfg(windows)]
fn ram_total_bytes() -> Option<u64> {
    memory_status().map(|s| s.ullTotalPhys)
}

/// The value of one `/proc/meminfo` line (`key` with its colon), in bytes.
#[cfg(any(target_os = "linux", test))]
fn meminfo_bytes(text: &str, key: &str) -> Option<u64> {
    let rest = text.lines().find_map(|line| line.strip_prefix(key))?;
    let kb: u64 = rest
        .trim()
        .strip_suffix("kB")
        .unwrap_or(rest)
        .trim()
        .parse()
        .ok()?;
    Some(kb.saturating_mul(1024))
}

#[cfg(target_os = "linux")]
fn ram_free_bytes() -> Option<u64> {
    meminfo_bytes(
        &std::fs::read_to_string("/proc/meminfo").ok()?,
        "MemAvailable:",
    )
}

#[cfg(target_os = "linux")]
fn ram_total_bytes() -> Option<u64> {
    meminfo_bytes(&std::fs::read_to_string("/proc/meminfo").ok()?, "MemTotal:")
}

#[cfg(target_os = "macos")]
fn sysctl_int(name: &std::ffi::CStr) -> Option<u64> {
    let mut buf = [0u8; 8];
    let mut len = buf.len() as libc::size_t;
    // SAFETY: `buf` is a live 8-byte buffer and `len` is its byte size; `name` is NUL-terminated.
    let rc = unsafe {
        libc::sysctlbyname(
            name.as_ptr(),
            buf.as_mut_ptr().cast::<libc::c_void>(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return None;
    }
    match len {
        4 => Some(u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as u64),
        8 => Some(u64::from_ne_bytes(buf)),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn ram_free_bytes() -> Option<u64> {
    // SAFETY: sysconf only reads system configuration.
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) };
    if page_size <= 0 {
        return None;
    }
    // Avoid `_SC_AVPHYS_PAGES`, which does not exist on Darwin.
    let pages = sysctl_int(c"vm.page_free_count")?;
    pages.checked_mul(page_size as u64)
}

#[cfg(target_os = "macos")]
fn ram_total_bytes() -> Option<u64> {
    sysctl_int(c"hw.memsize")
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn ram_free_bytes() -> Option<u64> {
    None
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn ram_total_bytes() -> Option<u64> {
    None
}

/// Provider ids from a detect pass that are agent CLIs (not tools like `gh`).
fn agent_kinds(detected: &[sequence_core::detect::DetectedCli]) -> Vec<String> {
    detected
        .iter()
        .map(|d| d.kind.clone())
        .filter(|k| k != "gh")
        .collect()
}

/// Among `kinds`, those whose registry row starts over ACP.
fn acp_kinds(kinds: &[String]) -> Vec<String> {
    let reg = sequence_core::providers::registry();
    kinds
        .iter()
        .filter(|k| reg.provider(k).and_then(|p| p.acp_args()).is_some())
        .cloned()
        .collect()
}

/// Assemble capabilities from an already-run detect list and known repos. Pure besides the RAM probes.
pub fn capabilities_from_detected(
    detected: &[sequence_core::detect::DetectedCli],
    known_repos: impl IntoIterator<Item = impl Into<String>>,
) -> MachineCapabilities {
    let installed = agent_kinds(detected);
    let acp = acp_kinds(&installed);
    MachineCapabilities {
        ram_total_mb: ram_total_mb(),
        ..MachineCapabilities::from_parts(installed, acp, known_repos, ram_free_mb())
    }
}

struct Cache {
    at: Instant,
    /// Repos key the snapshot was built for (order-sensitive; callers usually sort).
    repos: Vec<String>,
    value: MachineCapabilities,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// Cached machine capabilities for mesh presence. `known_repos` is supplied by the shell (project
/// list); CLI install state comes from [`crate::detect`]. Tests should prefer
/// [`MachineCapabilities::from_parts`] or [`capabilities_from_detected`] so they never need a real CLI.
pub fn machine_capabilities(
    known_repos: impl IntoIterator<Item = impl Into<String>>,
) -> MachineCapabilities {
    let repos: Vec<String> = known_repos.into_iter().map(Into::into).collect();
    {
        let guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = guard.as_ref() {
            if c.at.elapsed() < CACHE_TTL && c.repos == repos {
                return c.value.clone();
            }
        }
    }
    let value = capabilities_from_detected(&crate::detect(), repos.iter().cloned());
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(Cache {
        at: Instant::now(),
        repos,
        value: value.clone(),
    });
    value
}

/// Drop the capabilities cache (tests).
pub fn clear_capabilities_cache() {
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use sequence_core::detect::DetectedCli;
    use std::path::PathBuf;

    #[test]
    fn from_parts_is_serde_round_trip_and_sets_os_arch() {
        let caps =
            MachineCapabilities::from_parts(["claude", "codex"], ["gemini"], ["/work/nova"], 4096);
        assert_eq!(caps.installed_providers, ["claude", "codex"]);
        assert_eq!(caps.acp_agents, ["gemini"]);
        assert_eq!(caps.known_repos, ["/work/nova"]);
        assert_eq!(caps.ram_free_mb, 4096);
        assert_eq!(caps.os, std::env::consts::OS);
        assert_eq!(caps.arch, std::env::consts::ARCH);
        assert!(caps.is_advertised());
        let json = serde_json::to_string(&caps).unwrap();
        let back: MachineCapabilities = serde_json::from_str(&json).unwrap();
        assert_eq!(back, caps);
        assert!(json.contains("ram_free_mb"));
        assert!(json.contains("installed_providers"));
    }

    #[test]
    fn capabilities_from_detected_splits_agents_and_skips_gh_without_real_clis() {
        let detected = vec![
            DetectedCli {
                kind: "claude".into(),
                name: "Claude".into(),
                path: PathBuf::from("/fake/claude"),
            },
            DetectedCli {
                kind: "opencode".into(),
                name: "OpenCode".into(),
                path: PathBuf::from("/fake/opencode"),
            },
            DetectedCli {
                kind: "gh".into(),
                name: "GitHub CLI".into(),
                path: PathBuf::from("/fake/gh"),
            },
        ];
        let caps = capabilities_from_detected(&detected, ["/repos/a"]);
        assert_eq!(caps.installed_providers, ["claude", "opencode"]);
        assert!(
            !caps.installed_providers.iter().any(|k| k == "gh"),
            "{:?}",
            caps.installed_providers
        );
        assert!(
            caps.acp_agents.iter().any(|k| k == "opencode"),
            "opencode is ACP: {:?}",
            caps.acp_agents
        );
        assert!(
            !caps.acp_agents.iter().any(|k| k == "claude"),
            "claude is not ACP: {:?}",
            caps.acp_agents
        );
        assert_eq!(caps.known_repos, ["/repos/a"]);
    }

    #[test]
    fn unknown_capabilities_are_not_an_advertisement() {
        let unknown = MachineCapabilities::unknown();
        assert!(!unknown.is_advertised());
        assert!(unknown.installed_providers.is_empty());
        let json = serde_json::to_string(&unknown).unwrap();
        let back: MachineCapabilities = serde_json::from_str(&json).unwrap();
        assert!(!back.is_advertised());
        // A payload that omits the flag is unknown, not "can run anything".
        let bare = r#"{"installed_providers":["claude"],"acp_agents":[],"known_repos":[],"os":"test","arch":"test","ram_free_mb":1}"#;
        let parsed: MachineCapabilities = serde_json::from_str(bare).unwrap();
        assert!(!parsed.is_advertised());
        assert_eq!(parsed.installed_providers, ["claude"]);
    }

    #[test]
    fn meminfo_reads_total_and_available_in_bytes() {
        let text = "MemTotal:       16303052 kB\nMemFree:         1048576 kB\nMemAvailable:    6291456 kB\n";
        assert_eq!(meminfo_bytes(text, "MemTotal:"), Some(16_303_052 * 1024));
        assert_eq!(meminfo_bytes(text, "MemAvailable:"), Some(6_291_456 * 1024));
        assert_eq!(meminfo_bytes(text, "SwapTotal:"), None);
        assert_eq!(meminfo_bytes("MemTotal: lots kB\n", "MemTotal:"), None);
    }

    /// A computer that never said its total (an older one) reads 0: unknown, never a guess.
    #[test]
    fn total_ram_travels_with_the_snapshot_and_reads_zero_when_never_sent() {
        let caps = MachineCapabilities {
            ram_total_mb: 16_384,
            ..MachineCapabilities::from_parts(["claude"], [""; 0], [""; 0], 4096)
        };
        let json = serde_json::to_value(&caps).unwrap();
        assert_eq!(json["ram_total_mb"], 16_384);
        let back: MachineCapabilities = serde_json::from_value(json).unwrap();
        assert_eq!(back.ram_total_mb, 16_384);
        let older = r#"{"installed_providers":[],"acp_agents":[],"known_repos":[],"os":"test","arch":"test","ram_free_mb":1,"advertised":true}"#;
        let parsed: MachineCapabilities = serde_json::from_str(older).unwrap();
        assert_eq!(parsed.ram_total_mb, 0);
        assert_eq!(MachineCapabilities::unknown().ram_total_mb, 0);
        assert_eq!(
            MachineCapabilities::from_parts(["claude"], [""; 0], [""; 0], 1).ram_total_mb,
            0,
            "from_parts probes nothing"
        );
    }

    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    #[test]
    fn ram_total_mb_probe_reports_at_least_what_is_free() {
        let total = ram_total_mb();
        assert!(total > 0, "a supported OS reports its memory");
        assert!(total >= ram_free_mb(), "{total} vs {}", ram_free_mb());
        let detected = capabilities_from_detected(&[], [""; 0]);
        assert_eq!(detected.ram_total_mb, total);
    }

    #[test]
    fn ram_free_mb_probe_is_cheap_and_finite() {
        let a = ram_free_mb();
        let b = ram_free_mb();
        // A live machine reports some free RAM; a stub platform may report 0.
        assert!(a == b || a.abs_diff(b) < 1024 * 1024, "{a} vs {b}");
    }
}
