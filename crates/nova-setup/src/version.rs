use std::{fmt, str::FromStr};

/// `0.3.0`. What a person reads leaves out a last zero: `0.3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

/// Which version a program is and when it was made. The one that compares larger is newer.
pub type Made = (Version, Vec<u32>);

impl FromStr for Version {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, ()> {
        let mut parts = text.split('.').map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| part.parse().ok()).flatten().ok_or(())
        });
        let mut next = || parts.next().unwrap_or(Err(()));
        let version = Self(next()?, next()?, next()?);
        if parts.next().is_some() { Err(()) } else { Ok(version) }
    }
}

impl Version {
    /// All three numbers, as a release is called.
    pub fn whole(self) -> String {
        format!("{}.{}.{}", self.0, self.1, self.2)
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.0, self.1)?;
        if self.2 > 0 { write!(f, ".{}", self.2) } else { Ok(()) }
    }
}

/// One program: its version and the start of its sum, so that two of the same number never get in each other's way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id {
    pub version: Version,
    pub sum: [u8; 4],
}

impl FromStr for Id {
    type Err = ();
    fn from_str(text: &str) -> Result<Self, ()> {
        let (version, sum) = text.split_once('-').ok_or(())?;
        if sum.len() != 8 || !sum.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(());
        }
        let sum = u32::from_str_radix(sum, 16).map_err(|_| ())?.to_be_bytes();
        Ok(Self { version: version.parse()?, sum })
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Version(a, b, c) = self.version;
        write!(f, "{a}.{b}.{c}-{:08x}", u32::from_be_bytes(self.sum))
    }
}

#[test]
fn versions_compare_as_numbers_and_read_short() {
    let of = |text: &str| text.parse::<Version>();
    assert!(of("0.10.0") > of("0.9.9"));
    assert_eq!(of("0.3.0").unwrap().to_string(), "0.3");
    assert_eq!(of("0.3.1").unwrap().to_string(), "0.3.1");
    for wrong in ["", "1", "1.2", "1.2.3.4", "1.2.x", "+1.2.3", "1.2.-3", "1.2.99999999999"] {
        assert_eq!(of(wrong), Err(()), "{wrong}");
    }
    let id = "0.3.0-00ab12cd";
    assert_eq!(id.parse::<Id>().unwrap().to_string(), id);
    assert_eq!("0.3.0-00ab12c".parse::<Id>(), Err(()));
}
