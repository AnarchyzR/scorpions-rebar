//! The firmware's list of the PC's memory. Windows' own start program has room for 1024 entries, some of
//! its own among them, and stops with 0xC000009A where there are more: physicsdolphin read that in
//! winload.efi (issue #146 of nv-uefi-unlocker), where 998 entries still started and 1005 did not. Some
//! boards come close to that by themselves, and everything that is loaded or let go before Windows adds a
//! few (issue #13 here, a Gigabyte X570).
//!
//! Most of these entries are tiny free gaps between what the firmware took for itself until the system
//! has started. Where the list is long, the gaps are taken as well, in the same way: the firmware then
//! lists a gap and its neighbours as one. The system gets all of that back when it has started, as always.

use crate::uefi::*;
use core::ffi::c_void;
use core::fmt;
use core::ptr::{null_mut, read_unaligned};

/// More than this is a long list. Up to about 1000 is known to start.
const LONG: usize = 900;
/// The gaps that are closed, in pages of 4 KB: up to 64 KB first, and up to 1 MB if that was not enough.
const GAPS: [u64; 2] = [16, 256];
/// Below this nothing is touched: there is little of it, and every system needs some to start.
const LOW: u64 = 1 << 20;
const CODE: u32 = 3;
const DATA: u32 = 4;
const FREE: u32 = 7;
/// `AllocatePages`: at the address given.
const AT: u32 = 2;

/// One entry: what it is, where, how many pages, and what this memory can do.
#[derive(Clone, Copy)]
pub struct Entry {
    pub kind: u32,
    pub base: u64,
    pub pages: u64,
    can: u64,
}

impl Entry {
    fn end(&self) -> u64 {
        self.base.saturating_add(self.pages << 12)
    }

    fn gap(&self, most: u64) -> bool {
        self.kind == FREE && self.pages <= most
    }
}

/// A copy of the list.
pub struct Map {
    at: *mut c_void,
    size: usize,
    step: usize,
}

impl Map {
    /// # Safety
    /// `bs` is the firmware's.
    pub unsafe fn read(bs: &BootServices) -> Option<Map> {
        let (mut size, mut key, mut step, mut version) = (0usize, 0usize, 0usize, 0u32);
        let mut at: *mut c_void = null_mut();
        // SAFETY: as the caller says; the list goes into the buffer made for it.
        unsafe {
            (bs.get_memory_map)(&mut size, null_mut(), &mut key, &mut step, &mut version);
            size += 8192;
            if (bs.allocate_pool)(LOADER_DATA, size, &mut at) != 0 {
                return None;
            }
            if (bs.get_memory_map)(&mut size, at, &mut key, &mut step, &mut version) != 0 || step < 40 {
                (bs.free_pool)(at);
                return None;
            }
        }
        Some(Map { at, size, step })
    }

    pub fn entries(&self) -> impl Iterator<Item = Entry> + '_ {
        (0..self.size / self.step).map(|i| {
            // SAFETY: inside the buffer that `read` filled.
            unsafe {
                let d = self.at.cast::<u8>().add(i * self.step);
                Entry {
                    kind: read_unaligned(d.cast::<u32>()),
                    base: read_unaligned(d.add(8).cast::<u64>()),
                    pages: read_unaligned(d.add(24).cast::<u64>()),
                    can: read_unaligned(d.add(32).cast::<u64>()),
                }
            }
        })
    }

    pub fn count(&self) -> Count {
        Count { all: self.size / self.step, gaps: self.entries().filter(|e| e.gap(GAPS[0])).count() }
    }

    /// # Safety
    /// `bs` is the firmware's this was read from.
    pub unsafe fn free(self, bs: &BootServices) {
        // SAFETY: made in `read`.
        unsafe { (bs.free_pool)(self.at) };
    }
}

/// How long the list is.
#[derive(Clone, Copy)]
pub struct Count {
    pub all: usize,
    gaps: usize,
}

impl fmt::Display for Count {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} entries, {} of them free and 64 KB or smaller", self.all, self.gaps)
    }
}

/// # Safety
/// `bs` is the firmware's.
unsafe fn count(bs: &BootServices) -> Option<Count> {
    // SAFETY: as the caller says.
    unsafe {
        let map = Map::read(bs)?;
        let n = map.count();
        map.free(bs);
        Some(n)
    }
}

/// The list's length, if it is so long that Windows may not start.
///
/// # Safety
/// `bs` is the firmware's.
pub unsafe fn long(bs: &BootServices) -> Option<Count> {
    // SAFETY: as the caller says.
    unsafe { count(bs) }.filter(|n| n.all > LONG)
}

/// What [`close_gaps`] did: the gaps closed, their pages, and how long the list is now.
pub struct Closed {
    gaps: usize,
    pages: u64,
    now: Option<Count>,
}

impl fmt::Display for Closed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} gaps closed, {} KB in all; the list now: ", self.gaps, self.pages << 2)?;
        match self.now {
            Some(n) if n.all > LONG => write!(f, "{n}, still long: Windows may stop with 0xC000009A"),
            Some(n) => write!(f, "{n}"),
            None => f.write_str("not readable"),
        }
    }
}

/// Closes the small gaps, until the list is short enough. For the last moment before the system starts.
///
/// # Safety
/// `bs` is the firmware's.
pub unsafe fn close_gaps(bs: &BootServices) -> Closed {
    let mut done = Closed { gaps: 0, pages: 0, now: None };
    for most in GAPS {
        // SAFETY: as the caller says. The firmware itself says no where something is not free any more.
        unsafe {
            let Some(map) = Map::read(bs) else { break };
            for gap in map.entries().filter(|e| e.gap(most) && e.base >= LOW) {
                let beside = |near: fn(&Entry, &Entry) -> bool| {
                    map.entries().find(|e| near(e, &gap) && e.can == gap.can && matches!(e.kind, CODE | DATA)).map(|e| e.kind)
                };
                let sides = [beside(|e, gap| e.end() == gap.base), beside(|e, gap| e.base == gap.end())];
                // As both sides are, or else as one is: with neither, the list would not get shorter.
                let kind = match sides {
                    [Some(a), Some(b)] if a == b => a,
                    s if s.contains(&Some(DATA)) => DATA,
                    s if s.contains(&Some(CODE)) => CODE,
                    _ => continue,
                };
                let mut at = gap.base;
                if (bs.allocate_pages)(AT, kind, gap.pages as usize, &mut at) == 0 {
                    done.gaps += 1;
                    done.pages += gap.pages;
                }
            }
            map.free(bs);
            done.now = count(bs);
        }
        if done.now.is_none_or(|n| n.all <= LONG) {
            break;
        }
    }
    done
}
