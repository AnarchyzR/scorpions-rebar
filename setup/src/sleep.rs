//! Sleep: the card forgets the size of its window then. The start program can have Windows set it up again
//! when the PC wakes, but has to know what ACPI calls the card's slot, and only Windows can tell. So the
//! setup notes it beside the program: the start program's `wake.rs` says what is done with it.

use crate::t;
use crate::win::*;
use std::ffi::c_void;

/// The note, beside the program.
pub const NOTE: &str = "scorpions-rebar-sleep.txt";

/// What the start program's table adds for the card: Windows shows it once it has the table.
const OURS: &str = "ACPI(SRBR)";
/// Ends a line whose path goes on to the board's own device for the card.
const THEIRS: &str = " card";

/// Writes the note into this folder, or takes an old one away where there is nothing to say. What nobody has
/// tried on a real PC yet is only in it with a yes to [`question`], so not here.
pub fn note(root: &str) -> std::io::Result<()> {
    write(root, &tried(&here()))
}

/// The same with a yes.
pub fn note_all(root: &str) -> std::io::Result<()> {
    write(root, &here())
}

pub fn tried(lines: &[String]) -> Vec<String> {
    lines.iter().filter(|l| !l.ends_with(THEIRS)).cloned().collect()
}

/// Whether to ask at all: only for a card that the start program would do it for, and never on a laptop.
pub fn asks(lines: &[String], laptop: bool) -> bool {
    let needs = |l: &String| {
        let device = l.strip_suffix(THEIRS)?.split_once(" 10de:")?.1;
        Some(matches!(u32::from_str_radix(device, 16).ok()?, 0x1e00..=0x1fff | 0x2180..=0x21ff))
    };
    !laptop && lines.iter().any(|l| needs(l) == Some(true))
}

pub fn question() -> &'static str {
    t!(
        "Try the fix for sleep too?\n\nIn sleep, your graphics card forgets the big window, and the screen can stay black until you switch the PC off. With this fix, Windows sets the card up again when the PC wakes.\n\nOn a board like yours nobody has tried it on a real PC yet. If Windows stops with a blue screen when it starts with the big window: start with N, put the files on again with this setup, and click No here.\n\nIf you click No, set sleep to \"Never\" in Windows' power settings."
    )
}

/// The lines for this PC.
pub fn here() -> Vec<String> {
    lines(&cards())
}

pub fn write(root: &str, lines: &[String]) -> std::io::Result<()> {
    let path = format!("{root}{NOTE}");
    if lines.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let text = format!("{}\r\n\r\nWhere Windows has the graphics card. With this, Scorpion's Rebar can have Windows set the card\r\nup again when the PC wakes from sleep. Without this file it does not.\r\n", lines.join("\r\n"));
    std::fs::write(path, text)
}

/// Whether the PC can sleep with the big window open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sleeps {
    Yes,
    /// It should, but nobody has tried it on a board that has its own entry for the card.
    Try,
    No,
}

/// What Windows shows of that. `table`: it lists the start program's table.
pub fn given(table: bool) -> Option<Sleeps> {
    seen(&cards(), table)
}

pub fn seen(cards: &[Card], table: bool) -> Option<Sleeps> {
    if cards.iter().any(|c| c.last() == Some(OURS)) {
        return Some(Sleeps::Yes);
    }
    (table && lines(cards).iter().any(|l| l.ends_with(THEIRS))).then_some(Sleeps::Try)
}

/// A graphics card as Windows has it.
#[derive(Clone, Debug, Default)]
pub struct Card {
    pub id: String,
    pub bus: u32,
    /// The device, then the function, 16 bits each.
    pub address: u32,
    /// The ways to it, in PCI's words and in ACPI's.
    pub paths: Vec<String>,
}

impl Card {
    /// What ACPI calls the card itself.
    fn last(&self) -> Option<&str> {
        self.paths.iter().find(|p| p.starts_with("ACPI("))?.split('#').next_back()
    }
}

fn cards() -> Vec<Card> {
    crate::setting::present("{4d36e968-e325-11ce-bfc1-08002be10318}")
        .into_iter()
        .filter_map(|id| {
            let mut dev = 0;
            if unsafe { CM_Locate_DevNodeW(&mut dev, wide(&id).as_ptr(), 0) } != 0 {
                return None;
            }
            let number = |what| Some(u32::from_le_bytes(property(dev, what)?.get(..4)?.try_into().ok()?));
            let paths = property(dev, 0x24)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<u16>>();
            let paths = paths.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect();
            Some(Card { id, bus: number(0x16)?, address: number(0x1d)?, paths })
        })
        .collect()
}

/// A line for each card that can have one.
pub fn lines(cards: &[Card]) -> Vec<String> {
    cards.iter().filter_map(line).collect()
}

/// `\_SB_.PCI0.GPP8 03.1 06:00.0 10de:1e89`: the slot in ACPI, the slot's device and function, the card's
/// bus, device and function, its vendor and device. Only for a card right below a slot that ACPI has. For the
/// card itself it can have nothing: there is room for something of our own, or that is there already ([`OURS`]).
/// Or the board has a device for it: `\_SB_.PCI0.PEG0.PEGP 01.0 01:00.0 10de:1e89 card`.
fn line(c: &Card) -> Option<String> {
    let inside = |s: &str, kind: &str| Some(s.strip_prefix(kind)?.strip_prefix('(')?.strip_suffix(')')?.to_string());
    let hex = |s: &str| u32::from_str_radix(s, 16).ok();
    // "PCI\VEN_10DE&DEV_1E89&SUBSYS_...".
    let id = c.id.to_uppercase();
    let part = |name: &str| hex(id.split_once(name)?.1.get(..4)?);
    let (vendor, device) = (part("VEN_")?, part("DEV_")?);
    let pci: Vec<&str> = c.paths.iter().find(|p| p.starts_with("PCIROOT("))?.split('#').collect();
    let acpi: Vec<&str> = c.paths.iter().find(|p| p.starts_with("ACPI("))?.split('#').collect();
    let ([_, .., slot, card], [names @ .., last]) = (&pci[..], &acpi[..]) else { return None };
    let slot = hex(&inside(slot, "PCI")?)?;
    if inside(card, "PCI")? != "0000" || c.address != 0 {
        return None;
    }
    let theirs = if *last == "PCI(0000)" || *last == OURS { None } else { Some(inside(last, "ACPI")?) };
    let mut names: Vec<String> = names.iter().map(|n| inside(n, "ACPI")).collect::<Option<_>>()?;
    let good = |n: &String| n.len() == 4 && n.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    // As many names as there are bridges from the root on, and the two before it.
    if names.len() != pci.len() || !names.iter().chain(&theirs).all(good) {
        return None;
    }
    let end = if theirs.is_some() { THEIRS } else { "" };
    names.extend(theirs);
    Some(format!("\\{} {:02x}.{} {:02x}:00.0 {vendor:04x}:{device:04x}{end}", names.join("."), slot >> 8, slot & 0xff, c.bus))
}

/// What Windows has on a device: 0x16 the number of its bus, 0x1d its place there, 0x24 the ways to it.
fn property(dev: u32, what: u32) -> Option<Vec<u8>> {
    let (mut b, mut len) = (vec![0u8; 4096], 4096);
    let r = unsafe { CM_Get_DevNode_Registry_PropertyW(dev, what, std::ptr::null_mut(), b.as_mut_ptr().cast(), &mut len, 0) };
    b.truncate(len as usize);
    (r == 0).then_some(b)
}

#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Locate_DevNodeW(dev: *mut u32, id: *const u16, flags: u32) -> u32;
    fn CM_Get_DevNode_Registry_PropertyW(dev: u32, what: u32, kind: *mut u32, data: *mut c_void, len: *mut u32, flags: u32) -> u32;
}
