//! What came of the last start through Scorpion's Rebar: its report on the stick says it. A start that
//! shows nothing on the screen tells it only with a beep, and many PCs cannot do that.

use crate::report::NONE;
use crate::sleep::Sleeps;
use crate::sys::{GetDriveTypeW, registry_keys};
use crate::win::{GetLogicalDrives, SetErrorMode, wide};
use std::io::Read;

/// As the start program writes them (src/report.rs and src/files.rs there).
pub const REPORT: &str = "scorpions-rebar.txt";
pub const RESULT: &str = "RESULT: ";
/// As its src/wake.rs writes it, for a card that Windows cannot set up again when the PC wakes from sleep.
pub const NO_TABLE: &str = "no table for waking: ";
/// More than a report ever has.
const MOST: u64 = 512 * 1024;

/// The last start, as its report has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Last {
    pub result: String,
    /// The drive with the report.
    pub drive: char,
    /// A card of it forgets its big window in sleep.
    pub forgets: bool,
}

impl Last {
    pub fn read(text: &str, drive: char) -> Option<Last> {
        Some(Last { result: result(text)?, drive, forgets: text.contains(NO_TABLE) })
    }
}

/// Whether the PC can sleep with the big window open, where that is known. `given`: what Windows shows of it. The
/// report alone never makes it a yes: it can be of another start.
pub fn sleeps(last: Option<&Last>, given: Option<Sleeps>) -> Option<Sleeps> {
    if last.is_some_and(|l| l.forgets && !l.result.contains(NONE)) { Some(Sleeps::No) } else { given }
}

/// Whether Windows lists the start program's table: below the kind of each table is who made it, then its name.
pub fn table() -> bool {
    const TABLES: &str = r"HARDWARE\ACPI";
    registry_keys(TABLES).iter().any(|t| registry_keys(&format!(r"{TABLES}\{t}\WALLSY")).iter().any(|k| k.starts_with("SREBAR")))
}

/// The last such line: a start adds one when it goes on, and one more when it comes back.
pub fn result(text: &str) -> Option<String> {
    if !text.starts_with("Scorpion's Rebar ") {
        return None;
    }
    let line = text.lines().rev().find_map(|l| l.strip_prefix(RESULT))?.trim();
    // Shown in a window of its own size, whatever stands in the file.
    Some(line.chars().filter(|c| matches!(c, ' '..='~')).take(150).collect::<String>()).filter(|l| !l.is_empty())
}

/// The newest one on this PC's drives and sticks. It only reads.
pub fn look() -> Option<Last> {
    // An empty card reader is no reason for a message.
    let drives = unsafe {
        SetErrorMode(1);
        GetLogicalDrives()
    };
    let found = (2..26).filter(|i| drives >> i & 1 != 0).map(|i| (b'A' + i) as char).filter_map(|letter| {
        let root = format!("{letter}:\\");
        // Sticks and disks alone: no network, no DVD.
        if !matches!(unsafe { GetDriveTypeW(wide(&root).as_ptr()) }, 2 | 3) {
            return None;
        }
        let file = std::fs::File::open(format!("{root}{REPORT}")).ok()?;
        let when = file.metadata().ok()?.modified().ok()?;
        let mut text = Vec::new();
        file.take(MOST).read_to_end(&mut text).ok()?;
        Some((when, Last::read(&String::from_utf8_lossy(&text), letter)?))
    });
    found.max_by_key(|f| f.0).map(|f| f.1)
}
