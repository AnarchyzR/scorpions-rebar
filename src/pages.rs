//! The firmware's page tables, with four levels. Read, and for the addresses of a big window the two bits that
//! keep the processor's cache out: on some boards everything above the memory counts as cached. There the
//! cache could answer for the card, and what is drawn on the screen could stay in it.
//! The tables are the firmware's own, in memory: the system makes its own ones, and a restart forgets these.

use crate::pc::Range;

const FRAME: u64 = 0x000f_ffff_ffff_f000;
const PRESENT: u64 = 1;
const WRITABLE: u64 = 2;
/// The page is this entry's own, not a table's with smaller ones.
const BIG: u64 = 1 << 7;
/// PWT and PCD: entry 3 of the processor's list of memory types, which is "uncached" (cpu.rs looks).
const UNCACHED: u64 = 0x18;

/// The entry that maps an address: where it is, what it says, how big its page is, and whether every level
/// lets it be written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leaf {
    pub at: u64,
    pub entry: u64,
    pub size: u64,
    pub writable: bool,
}

/// The pages of a place: how many, and whether a table with their entries is write-protected.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pages {
    pub n: usize,
    pub locked: bool,
}

impl Leaf {
    /// The bit that picks from the second half of the list of memory types.
    fn other_half(&self) -> bool {
        self.entry & if self.size == 4096 { 1 << 7 } else { 1 << 12 } != 0
    }
}

/// The entry that maps `at` to itself; `root` is the first table.
pub fn leaf(root: u64, at: u64, read: impl Fn(u64) -> u64) -> Option<Leaf> {
    if at >> 48 != 0 {
        return None;
    }
    let (mut table, mut writable) = (root & FRAME, true);
    for shift in [39u32, 30, 21, 12] {
        let place = table + (at >> shift & 0x1ff) * 8;
        let entry = read(place);
        if entry & PRESENT == 0 {
            return None;
        }
        writable &= entry & WRITABLE != 0;
        if shift == 12 || (shift < 39 && entry & BIG != 0) {
            let size = 1u64 << shift;
            return (entry & FRAME & !(size - 1) == at & !(size - 1)).then_some(Leaf { at: place, entry, size, writable });
        }
        table = entry & FRAME;
    }
    None
}

/// Every page of `room`, if all of them are as they have to be: mapped to themselves, none of them beginning
/// before `room`, cached as the processor sees fit (or uncached by [`set`], with `on`), and each entry in a table
/// that is mapped too.
pub fn all(root: u64, room: Range, on: bool, read: impl Fn(u64) -> u64) -> Result<Pages, &'static str> {
    let (mut p, mut at, mut seen) = (Pages { n: 0, locked: false }, room.base, u64::MAX);
    while at <= room.limit {
        let l = leaf(root, at, &read).filter(|l| l.writable).ok_or("the firmware does not map all of it")?;
        if at & (l.size - 1) != 0 {
            return Err("a page of it begins before it");
        }
        if l.entry & UNCACHED != if on { UNCACHED } else { 0 } || l.other_half() {
            return Err("the firmware's page tables already say something else there");
        }
        if l.at >> 12 != seen {
            seen = l.at >> 12;
            p.locked |= !leaf(root, l.at, &read).ok_or("the firmware does not map its own page tables")?.writable;
        }
        (p.n, at) = (p.n + 1, at + l.size);
    }
    Ok(p)
}

/// Keeps the cache out of all of `room`, or lets it in again. Nothing is written unless every page is as it has
/// to be. `changed` is told each page's address, for the processor to forget what it knew of it.
pub fn set(root: u64, room: Range, on: bool, read: impl Fn(u64) -> u64, mut write: impl FnMut(u64, u64), mut changed: impl FnMut(u64)) -> Result<(), &'static str> {
    all(root, room, !on, &read)?;
    let mut at = room.base;
    while at <= room.limit {
        let l = leaf(root, at, &read).ok_or("the firmware's page tables changed meanwhile")?;
        write(l.at, l.entry ^ UNCACHED);
        changed(at);
        at += l.size;
    }
    Ok(())
}
