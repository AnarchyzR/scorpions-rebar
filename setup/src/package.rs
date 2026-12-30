//! The two sticks, packed into this program by `build.rs`.

use crate::update::{Version, sha1};

pub struct File {
    /// Its place on the stick.
    pub path: &'static str,
    pub data: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/packages.rs"));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    /// Secure Boot off.
    Plain,
    /// Secure Boot on: starts through shim.
    Secure,
}

/// The public key on the Secure Boot stick: the project's, or in a build of somebody's own, theirs.
pub fn key() -> &'static [u8] {
    SECURE.iter().find(|f| f.path == "scorpions-rebar.cer").unwrap().data
}

/// Its fingerprint in two lines, as the blue screens show it.
pub fn fingerprint() -> [String; 2] {
    let all: Vec<String> = sha1(key()).unwrap_or_default().iter().map(|b| format!("{b:02x}")).collect();
    [all[..10].join(" "), all[10..].join(" ")]
}

impl Package {
    pub fn files(self) -> &'static [File] {
        match self {
            Package::Plain => PLAIN,
            Package::Secure => SECURE,
        }
    }

    /// What a stick has on it, by its READ ME FIRST.txt: which version, and which of the two.
    pub fn on_stick(text: &[u8]) -> Option<(Version, Package)> {
        let line = str::from_utf8(text.split(|&b| b == b'\n').next()?).ok()?.trim_end();
        let rest = line.strip_prefix("SCORPION'S REBAR ")?;
        let (version, more) = rest.split_once(',').unwrap_or((rest, ""));
        Some((Version::read(version)?, if more.contains("SECURE BOOT ON") { Package::Secure } else { Package::Plain }))
    }

    /// What only the other stick has: in the way when a stick changes from one to the other.
    pub fn leftovers(self) -> impl Iterator<Item = &'static str> {
        let other = if self == Package::Plain { Package::Secure } else { Package::Plain };
        other.files().iter().map(|f| f.path).filter(move |p| !self.files().iter().any(|f| f.path == *p))
    }
}
