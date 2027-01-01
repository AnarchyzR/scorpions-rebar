//! Boards that count every address above the memory as cached: there the cache could answer for the card, and
//! what is drawn on the screen could stay in it. The firmware is asked to count the windows' place as a card's,
//! with the calls it makes itself for a card above 4 GB (EDK II's PciHostBridgeDxe does it so): it then writes
//! the processor's registers for that (its MTRRs), on every core. The system finds them like this, and leaves
//! them so. A restart forgets them.

use crate::cpu::{Added, map, mapped, memory_type, msr, physical_bits, tables_for};
use crate::launch::Ended;
use crate::pc::Range;
use crate::report::Out;
use crate::uefi::*;
use core::ffi::c_void;
use core::fmt::Write;
use core::ptr::null_mut;
use core::sync::atomic::{AtomicUsize, Ordering::SeqCst};

/// "Write-back": cached as memory is.
const CACHED: u8 = 6;
/// Each of a place's parts that is looked at.
const STEP: u64 = 64 << 20;
/// A processor has 8 or 10 pairs.
const PAIRS: usize = 16;
/// A core that did not come back may never do so: nothing more is asked of the cores then.
const SILENT: &str = "the processor's other cores did not answer";

/// What one core says of all addresses: the type of those that no pair is for, and the pairs in use (a start
/// with a type, and a mask), zero where one is not.
#[derive(Clone, Copy)]
struct Types {
    other: u64,
    n: usize,
    pairs: [[u64; 2]; PAIRS],
}

impl Types {
    /// The core's that runs this.
    fn now() -> Types {
        // SAFETY: every x86-64 processor has these registers, and as many pairs as the first one says.
        unsafe {
            let mut t = Types { other: msr(0x2ff), n: (msr(0xfe) & 0xff) as usize, pairs: [[0; 2]; PAIRS] };
            for (i, p) in (0u32..).zip(t.pairs.iter_mut().take(t.n)) {
                let pair = [msr(0x200 + 2 * i), msr(0x201 + 2 * i)];
                if pair[1] >> 11 & 1 == 1 {
                    *p = pair;
                }
            }
            t
        }
    }

    /// Whether both say the same, in whatever order.
    fn same(&self, o: &Types) -> bool {
        let all = |a: &Types, b: &Types| a.pairs.iter().all(|p| b.pairs.contains(p));
        (self.other, self.n) == (o.other, o.n) && all(self, o) && all(o, self)
    }
}

/// The processor's memory types, for the report.
pub fn tell(out: &mut Out) {
    let t = Types::now();
    let _ = write!(out, "the processor's memory types: {}", t.other as u8);
    let used = || t.pairs.iter().filter(|p| p[1] != 0);
    for [base, mask] in used() {
        let size = 1u64 << (mask & 0x000f_ffff_ffff_f000).trailing_zeros().min(physical_bits());
        let start = base & 0x000f_ffff_ffff_f000;
        let _ = write!(out, ", {start:#x}-{:#x} {}", start + (size - 1), *base as u8);
    }
    let _ = writeln!(out, "; {} of {} pairs in use", used().count(), t.n);
}

/// What the other cores are asked, all at once.
struct Question {
    here: Types,
    asked: AtomicUsize,
    same: AtomicUsize,
}

/// One core's answer. It calls nothing of the firmware's, which only the first core may.
///
/// # Safety
/// `q` is a [`Question`] that stays until every core is done.
unsafe extern "efiapi" fn answer(q: *mut c_void) {
    // SAFETY: as the caller says; it is only read, but for the two counters.
    let q = unsafe { &*q.cast::<Question>() };
    if Types::now().same(&q.here) {
        q.same.fetch_add(1, SeqCst);
    }
    q.asked.fetch_add(1, SeqCst);
}

/// How many cores there are, if all of them say what this one does.
///
/// # Safety
/// `mp` is the firmware's.
unsafe fn every_core(mp: *mut MpServices) -> Result<usize, &'static str> {
    let (mut all, mut on) = (0, 0);
    // SAFETY: as the caller says. The call comes back when all cores are done, or after a second, once the
    // firmware has stopped the late ones. Where it cannot, it may not come back: the report is saved before.
    unsafe {
        if ((*mp).count)(mp, &mut all, &mut on) != 0 || on == 0 {
            return Err("the BIOS does not say how many cores the processor has");
        }
        let q = Question { here: Types::now(), asked: AtomicUsize::new(0), same: AtomicUsize::new(0) };
        if on > 1 && ((*mp).start_all)(mp, answer, 0, null_mut(), 1_000_000, (&raw const q).cast_mut().cast(), null_mut()) != 0 {
            return Err(SILENT);
        }
        if (q.asked.load(SeqCst), q.same.load(SeqCst)) != (on - 1, on - 1) {
            return Err("not all of the processor's cores say the same");
        }
    }
    Ok(on)
}

/// Adds `room` to the processor's page tables, where the firmware's own end before it or leave it out. They are
/// in memory: a restart forgets it, and the system makes tables of its own. `None`: it cannot be done, and
/// nothing was changed. `keep` saves the report before.
///
/// # Safety
/// `boot` is the firmware's, and `room` is a place for cards that nothing uses.
pub unsafe fn add_to_tables(boot: *mut BootServices, out: &mut Out, room: Range, keep: &mut dyn FnMut(&Out)) -> Option<Added> {
    let n = tables_for(room)?;
    let mut at = null_mut();
    // SAFETY: the firmware's call; with 4 KB more, `n` tables from a multiple of 4 KB on are inside. They stay,
    // as the firmware's own do.
    unsafe {
        if ((*boot).allocate_pool)(LOADER_DATA, (n + 1) * 4096, &mut at) != 0 || at.is_null() {
            return None;
        }
        let new = at.cast::<u8>().add(at.align_offset(4096)).cast::<u64>();
        new.write_bytes(0, n * 512);
        let _ = writeln!(out, "step: {:#x}-{:#x} is added to the page tables", room.base, room.limit);
        keep(out);
        let added = map(room, new);
        if parts(room).all(mapped) {
            let _ = writeln!(out, "the processor reaches it now");
            return Some(added);
        }
        added.take_out();
    }
    let _ = writeln!(out, "the processor still does not reach it");
    None
}

/// Places in all of `room`, close enough together to stand for it.
fn parts(room: Range) -> impl Iterator<Item = u64> + Clone {
    (room.base..room.limit).step_by(STEP as usize).chain([room.limit])
}

/// The firmware's calls for all this.
#[derive(Clone, Copy)]
pub struct Bios<'a> {
    dxe: &'a DxeServices,
    mp: *mut MpServices,
    boot: *mut BootServices,
}

impl<'a> Bios<'a> {
    /// Finds them. Every core has to say the same as this one already. Only reads. `keep` saves the report
    /// before the cores are asked.
    ///
    /// # Safety
    /// `st` is the firmware's, and its timer work goes on.
    pub unsafe fn find(st: &'a SystemTable, out: &mut Out, keep: &mut dyn FnMut(&Out)) -> Result<Bios<'a>, &'static str> {
        let mut mp: *mut MpServices = null_mut();
        // SAFETY: as the caller says; the table says itself that it is one.
        unsafe {
            let list = if st.table.is_null() { &[] } else { core::slice::from_raw_parts(st.table, st.tables.min(256)) };
            let at = list.iter().find(|t| t.guid == DXE_SERVICES).map_or(core::ptr::null(), |t| t.at.cast::<DxeServices>());
            if at.is_null() || (*at).hdr.signature != DXE_SIGNATURE {
                return Err("the BIOS does not show its calls for that");
            }
            if ((*st.boot).locate_protocol)(&MP_SERVICES, null_mut(), (&raw mut mp).cast()) != 0 || mp.is_null() {
                return Err("the BIOS does not let the other cores be asked");
            }
            if Types::now().n > PAIRS {
                return Err("the processor has more registers for it than this program knows");
            }
            let _ = writeln!(out, "step: the processor's other cores are asked");
            keep(out);
            every_core(mp)?;
            Ok(Bios { dxe: &*at, mp, boot: st.boot })
        }
    }

    /// Whether nothing is in all of `room` so far, and it is cached as memory is. Only reads.
    pub fn can(&self, room: Range) -> Result<(), &'static str> {
        self.free(room)?;
        if [room.base, room.limit].iter().any(|&at| memory_type(at) != CACHED) {
            return Err("the processor does not cache it in the usual way");
        }
        Ok(())
    }

    /// Whether the BIOS has nothing in all of `room`, so that it can be asked to take the place as a card's
    /// and map it. Only reads.
    pub fn can_reach(&self, room: Range) -> Result<(), &'static str> {
        self.free(room)
    }

    /// Whether nothing is in all of `room` so far. Only reads.
    fn free(&self, room: Range) -> Result<(), &'static str> {
        let mut part = Space { base: 0, len: 0, can: 0, is: 0, kind: CARDS, image: null_mut(), device: null_mut() };
        // SAFETY: the firmware's call, found by `find`.
        if unsafe { (self.dxe.describe)(room.base, &mut part) } != 0 {
            return Err("the BIOS does not know such high addresses");
        }
        if part.kind != NOTHING || part.base > room.base || part.base.saturating_add(part.len) <= room.limit {
            return Err("the BIOS has something there already");
        }
        Ok(())
    }

    /// Has the firmware take `room` as a card's, so that its page tables reach it; where they still do not,
    /// this program adds the place to them. The processor must not cache it, on any core. If that does not
    /// work, it is all as it was, or [`Ended::NotBack`]. `keep` saves the report before the first call.
    ///
    /// # Safety
    /// The firmware's timer work goes on, and nothing is in `room`.
    pub unsafe fn reach(self, out: &mut Out, room: Range, keep: &mut dyn FnMut(&Out)) -> Result<Kept<'a>, Ended> {
        self.can_reach(room).map_err(Ended::Untouched)?;
        let mut kept = Kept { bios: self, room, before: Types::now(), added: None };
        let len = room.limit - room.base + 1;
        let _ = writeln!(out, "step: the BIOS is asked to reach {:#x}-{:#x}", room.base, room.limit);
        keep(out);
        // SAFETY: as the caller says.
        unsafe {
            let added = (self.dxe.add)(CARDS, room.base, len, UNCACHED | WRITE_BACK);
            if added != 0 {
                let _ = writeln!(out, "it did not take the place: status {added:#x}");
                return Err(Ended::Untouched("the BIOS did not take the window's place as one for cards"));
            }
            let status = (self.dxe.set)(room.base, len, UNCACHED);
            let _ = writeln!(out, "it says: status {status:#x}");
            let mut spots = parts(room);
            // Many only change the cache then, and add nothing to the page tables.
            if !spots.clone().all(mapped) {
                kept.added = add_to_tables(self.boot, out, room, keep);
            }
            tell(out);
            let why = if !spots.clone().all(mapped) {
                "the firmware still does not reach the window's place"
            } else if !spots.all(|at| memory_type(at) <= 1) {
                "the processor's cache is in the window's place"
            } else {
                match every_core(self.mp) {
                    Ok(n) => {
                        let by = if kept.added.is_some() { "with this program's page tables" } else { "by itself" };
                        let _ = writeln!(out, "the firmware reaches it {by}, and all {n} cores say the same");
                        return Ok(kept);
                    }
                    Err(why) => why,
                }
            };
            let _ = writeln!(out, "{why}");
            // The firmware would wait for that core without an end.
            Err(if why != SILENT && kept.unmap(out, keep) { Ended::Back(why) } else { Ended::NotBack(why) })
        }
    }

    /// Has the firmware keep the cache out of `room`, on every core. If that does not work, it is all as it
    /// was, or [`Ended::NotBack`]. `keep` saves the report before the first call.
    ///
    /// # Safety
    /// The firmware's timer work goes on, and nothing is in `room`.
    pub unsafe fn keep_out(self, out: &mut Out, room: Range, keep: &mut dyn FnMut(&Out)) -> Result<Kept<'a>, Ended> {
        self.can(room).map_err(Ended::Untouched)?;
        let kept = Kept { bios: self, room, before: Types::now(), added: None };
        let len = room.limit - room.base + 1;
        let _ = writeln!(out, "step: the BIOS is asked to keep the cache out of {:#x}-{:#x}", room.base, room.limit);
        keep(out);
        // SAFETY: as the caller says.
        unsafe {
            let added = (self.dxe.add)(CARDS, room.base, len, UNCACHED | WRITE_BACK);
            if added != 0 {
                let _ = writeln!(out, "it did not take the place: status {added:#x}");
                return Err(Ended::Untouched("the BIOS did not take the window's place as one for cards"));
            }
            let status = (self.dxe.set)(room.base, len, UNCACHED);
            let _ = writeln!(out, "it says: status {status:#x}");
            tell(out);
            let mut spots = parts(room);
            let why = if status != 0 {
                "the BIOS could not keep the processor's cache out of the window's place"
            } else if !spots.all(|at| memory_type(at) == 0) {
                "the processor's cache is still in the window's place"
            } else {
                match every_core(self.mp) {
                    Ok(n) => {
                        let _ = writeln!(out, "the cache is kept out, and all {n} cores say so");
                        return Ok(kept);
                    }
                    Err(why) => why,
                }
            };
            let _ = writeln!(out, "{why}");
            // The firmware would wait for that core without an end.
            Err(if why != SILENT && kept.let_in(out, keep) { Ended::Back(why) } else { Ended::NotBack(why) })
        }
    }
}

/// A place that the cache is kept out of, and what the processor said before.
pub struct Kept<'a> {
    bios: Bios<'a>,
    room: Range,
    before: Types,
    /// What this program added to the page tables for it.
    added: Option<Added>,
}

impl Kept<'_> {
    /// Lets the cache in again; whether every core says what it said at first. `keep` saves the report before.
    ///
    /// # Safety
    /// The firmware still has the PC, its timer work goes on, and nothing is in the place any more.
    pub unsafe fn let_in(&self, out: &mut Out, keep: &mut dyn FnMut(&Out)) -> bool {
        let (base, len) = (self.room.base, self.room.limit - self.room.base + 1);
        let _ = writeln!(out, "step: the cache is let in again");
        keep(out);
        // SAFETY: as the caller says.
        let (set, removed, cores) = unsafe { ((self.bios.dxe.set)(base, len, WRITE_BACK), (self.bios.dxe.remove)(base, len), every_core(self.bios.mp)) };
        let same = removed == 0 && cores.is_ok() && Types::now().same(&self.before);
        let _ = writeln!(out, "it says: status {set:#x} and {removed:#x}; as it was: {same}");
        same
    }

    /// Takes the place out of the firmware's map again. `keep` saves the report before.
    ///
    /// # Safety
    /// As for [`Self::let_in`].
    pub unsafe fn unmap(&self, out: &mut Out, keep: &mut dyn FnMut(&Out)) -> bool {
        let (base, len) = (self.room.base, self.room.limit - self.room.base + 1);
        let _ = writeln!(out, "step: the firmware is asked to leave {:#x}-{:#x}", base, self.room.limit);
        keep(out);
        // SAFETY: as the caller says. Write-back first only where a pair of registers was written for the place,
        // so that it is free again: elsewhere that would write one.
        let (set, removed, cores) = unsafe {
            if let Some(a) = &self.added {
                a.take_out();
            }
            let set = if Types::now().same(&self.before) { 0 } else { (self.bios.dxe.set)(base, len, WRITE_BACK) };
            (set, (self.bios.dxe.remove)(base, len), every_core(self.bios.mp))
        };
        let same = removed == 0 && cores.is_ok() && Types::now().same(&self.before);
        let _ = writeln!(out, "it says: status {set:#x} and {removed:#x}; as it was: {same}");
        same
    }
}
