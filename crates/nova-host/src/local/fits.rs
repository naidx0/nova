//! Which model fits this computer, with how much it keeps in mind, and which ones Nova offers.

use nova_model::local::{LocalModel, OLLAMA};

pub(super) const GIGA: u64 = 1 << 30;
/// Less than this forgets in the middle of a task what it was to do: the instructions of an agent alone take a good part.
pub(super) const LEAST: u64 = 32 << 10;
/// What the makers of these programs name for work on code.
const GOOD: u64 = 64 << 10;
/// What one token in mind takes: a guess on the high side until the try, which measures it.
const EACH: u64 = 64 << 10;

/// Where models can run here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// Bytes of the graphics card, where it has memory of its own.
    pub card: Option<u64>,
    /// Bytes of the computer.
    pub all: u64,
}

impl Room {
    pub(super) fn whole(self) -> u64 {
        self.card.unwrap_or(self.all)
    }

    /// Eight gigabytes or a third stay free for everything else, whichever is more.
    fn spare(self) -> u64 {
        self.all.saturating_sub((self.all / 3).max(8 * GIGA))
    }

    /// So much of `whole` one may take.
    pub(super) fn most(self) -> u64 {
        self.card.unwrap_or_else(|| self.spare())
    }

    /// The model itself has to lie on the card. What it keeps in mind may lie beside it, and then the try says that it is slow.
    pub(super) fn takes(self, size: u64, whole: u64) -> bool {
        match self.card {
            Some(card) => size <= card && whole <= card + self.spare(),
            None => whole <= self.spare(),
        }
    }

    /// What Ollama gives a model by itself, by the memory it finds: https://docs.ollama.com/context-length. Never less than
    /// that, or Nova would make it worse.
    fn usual(self) -> u64 {
        match self.whole() / GIGA {
            0..24 => 4 << 10,
            24..48 => 32 << 10,
            _ => 256 << 10,
        }
    }

    /// How many tokens such a model may keep in mind here, of at most `can`. Nothing: it does not fit.
    pub(super) fn keeps(self, size: u64, can: u64) -> Option<u64> {
        let can = if can == 0 { u64::MAX } else { can };
        [self.usual().max(GOOD), GOOD, LEAST]
            .into_iter()
            .map(|it| it.min(can))
            .find(|keeps| self.takes(size, with(size, *keeps)))
    }
}

/// In memory, when it keeps so many tokens in mind.
pub(super) fn with(size: u64, keeps: u64) -> u64 {
    size + keeps * EACH
}

/// Name, label, bytes to download, tokens it can keep in mind at most, and what it is good for in the words of its maker.
type Offer = (&'static str, &'static str, u64, u64, &'static str);

/// The largest that fits comes first. Read from Ollama's own pages on 28 December 2026.
const OFFERS: [Offer; 4] = [
    (
        "muse-glimmer-1.5:30b",
        "Muse Glimmer 1.5 30B",
        19_000_000_000,
        1 << 20,
        "The largest, for a computer with much memory",
    ),
    ("qwen3.8:27b", "Qwen 3.8 27B", 18_500_000_000, 256 << 10, "For code and longer tasks"),
    ("mimo-v2.6:9b", "MiMo 2.6 9B", 7_000_000_000, 256 << 10, "Small, made for code"),
    ("gemma4:12b", "Gemma 4 12B", 7_800_000_000, 256 << 10, "Small, for text and code"),
];

/// Three of them at most.
pub(super) fn offers(room: Room) -> Vec<LocalModel> {
    let fits = OFFERS.iter().filter_map(|(name, label, size, can, words)| {
        let keeps = room.keeps(*size, *can)?;
        Some(LocalModel {
            id: format!("{OLLAMA}/{name}"),
            label: (*label).into(),
            by: "Ollama".into(),
            size: *size,
            takes: with(*size, keeps),
            keeps,
            words: (*words).into(),
            ..LocalModel::default()
        })
    });
    fits.take(3).collect()
}

/// What a person calls it.
pub(super) fn label(name: &str) -> String {
    let known = OFFERS.iter().find(|it| it.0 == name).map(|it| it.1);
    known.unwrap_or_else(|| name.strip_suffix(":latest").unwrap_or(name)).into()
}

/// What this computer has.
pub fn room() -> Room {
    static ROOM: std::sync::OnceLock<Room> = std::sync::OnceLock::new();
    *ROOM.get_or_init(|| Room {
        card: if cfg!(target_os = "macos") { None } else { card() },
        all: crate::load::memory(),
    })
}

/// The driver of such a card brings this program. Without it nobody knows of a card, and the memory of the computer counts.
fn card() -> Option<u64> {
    let mut asks = std::process::Command::new("nvidia-smi");
    asks.args(["--query-gpu=memory.total", "--format=csv,noheader,nounits"]).stdin(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(
        &mut asks,
        windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
    );
    largest(&String::from_utf8_lossy(&asks.output().ok()?.stdout))
}

/// One line for each card, in MiB.
fn largest(says: &str) -> Option<u64> {
    says.lines().filter_map(|it| it.trim().parse::<u64>().ok()).max().map(|it| it << 20)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(card: Option<u64>, all: u64) -> Vec<String> {
        offers(Room { card: card.map(|it| it * GIGA), all: all * GIGA }).into_iter().map(|it| it.id).collect()
    }

    #[test]
    fn only_what_leaves_room_for_everything_else_is_offered() {
        assert_eq!(names(None, 8), [""; 0]);
        assert_eq!(names(None, 16), [""; 0], "8 stay free, and with its mind the smallest takes more than the rest");
        assert_eq!(names(None, 24), ["ollama/mimo-v2.6:9b", "ollama/gemma4:12b"]);
        assert_eq!(names(None, 32).len(), 3);
        assert_eq!(names(None, 32)[0], "ollama/muse-glimmer-1.5:30b");
        assert_eq!(names(Some(8), 32), ["ollama/mimo-v2.6:9b", "ollama/gemma4:12b"], "its mind lies beside the card");
        assert_eq!(names(Some(4), 64), [""; 0], "the model itself does not fit there");
    }

    #[test]
    fn it_never_keeps_less_in_mind_than_without_nova() {
        let keeps = |all, can| Room { card: None, all: all * GIGA }.keeps(7 * GIGA, can);
        assert_eq!(keeps(24, 256 << 10), Some(64 << 10));
        assert_eq!(keeps(18, 256 << 10), Some(32 << 10), "less, when more does not fit");
        assert_eq!(keeps(64, 256 << 10), Some(256 << 10), "what Ollama gives there by itself");
        assert_eq!(keeps(64, 128 << 10), Some(128 << 10), "never more than it can");
        assert_eq!(keeps(24, 0), Some(64 << 10), "nobody said what it can");
        assert_eq!(keeps(16, 256 << 10), None);
    }

    #[test]
    fn the_largest_card_counts() {
        assert_eq!(largest("8192\r\n24576\r\n"), Some(24 * GIGA));
        assert_eq!(largest("NVIDIA-SMI has failed"), None);
    }
}
