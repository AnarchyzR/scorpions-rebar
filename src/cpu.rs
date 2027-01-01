//! The processor: its registers, its page tables, and plain reads and writes of device memory.
//! Under `cargo test` all of it is the simulated PC's (tests.rs).

#[cfg(not(test))]
pub use real::*;
#[cfg(test)]
pub use crate::tests::model::{amd_config, amd_processor, config_peek, Added, config_poke, intel_processor, map, msr, page_entry_maps as mapped, peek, physical_bits, poke, port_in, port_out, tables_for};

#[cfg(not(test))]
mod real {
    use crate::pc::Range;
    use core::arch::asm;

    /// The most GB that are added: a window of 64 GB, and what it may touch before and behind.
    const GBS: usize = 66;

    /// The first letters of the processor's maker.
    fn maker() -> u32 {
        let b: u32;
        // SAFETY: every x86-64 processor has leaf 0; rbx is LLVM's own and is put back.
        unsafe { asm!("push rbx", "cpuid", "mov {0:e}, ebx", "pop rbx", out(reg) b, inout("eax") 0u32 => _, out("ecx") _, out("edx") _) };
        b
    }

    pub fn amd_processor() -> bool {
        maker() == u32::from_le_bytes(*b"Auth")
    }

    pub fn intel_processor() -> bool {
        maker() == u32::from_le_bytes(*b"Genu")
    }

    /// How many address bits the processor has.
    pub fn physical_bits() -> u32 {
        let (most, a): (u32, u32);
        // SAFETY: as in `maker`; leaf 0x80000008 is asked for only if there is one.
        unsafe {
            asm!("push rbx", "cpuid", "pop rbx", inout("eax") 0x8000_0000u32 => most, out("ecx") _, out("edx") _);
            if most < 0x8000_0008 {
                return 36;
            }
            asm!("push rbx", "cpuid", "pop rbx", inout("eax") 0x8000_0008u32 => a, out("ecx") _, out("edx") _);
        }
        a & 0xff
    }

    /// A model-specific register.
    ///
    /// # Safety
    /// The processor has the register.
    pub unsafe fn msr(n: u32) -> u64 {
        let (lo, hi): (u32, u32);
        // SAFETY: as the caller says; boot services run in ring 0.
        unsafe { asm!("rdmsr", in("ecx") n, out("eax") lo, out("edx") hi, options(nomem, nostack, preserves_flags)) };
        (u64::from(hi) << 32) | u64::from(lo)
    }

    /// A byte from one of the PC's old ports.
    ///
    /// # Safety
    /// Reading this port changes nothing.
    pub unsafe fn port_in(port: u16) -> u8 {
        let v: u8;
        // SAFETY: as the caller says; boot services run in ring 0.
        unsafe { asm!("in al, dx", in("dx") port, out("al") v, options(nomem, nostack, preserves_flags)) };
        v
    }

    /// # Safety
    /// This port may be written.
    pub unsafe fn port_out(port: u16, v: u8) {
        // SAFETY: as the caller says; boot services run in ring 0.
        unsafe { asm!("out dx, al", in("dx") port, in("al") v, options(nomem, nostack, preserves_flags)) };
    }

    const FRAME: u64 = 0x000f_ffff_ffff_f000;

    /// Whether the processor's page tables map `at` to itself, writable. Read only; four levels
    /// alone (five: no).
    pub fn mapped(at: u64) -> bool {
        let (cr3, cr4): (u64, u64);
        // SAFETY: reads of the control registers, in ring 0.
        unsafe {
            asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
            asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
        }
        if cr4 >> 12 & 1 == 1 || at >> 48 != 0 {
            return false;
        }
        let mut table = cr3 & FRAME;
        for shift in [39u32, 30, 21, 12] {
            // SAFETY: the firmware maps memory, its page tables included, to itself.
            let entry = unsafe { core::ptr::read_volatile((table + (at >> shift & 0x1ff) * 8) as *const u64) };
            if entry & 3 != 3 {
                return false;
            }
            if shift == 12 || (shift < 39 && entry >> 7 & 1 == 1) {
                let offset = (1u64 << shift) - 1;
                return entry & FRAME & !offset == at & !offset;
            }
            table = entry & FRAME;
        }
        false
    }

    const PRESENT: u64 = 3;
    /// Present, writable, not cached, and the whole part of 1 GB or 2 MB at once.
    const WHOLE: u64 = 0x9b;

    /// The topmost page table, if it can be added to here: four levels, and no shadow stacks, which do not let
    /// the tables' write protection be lifted.
    fn tables() -> Option<*mut u64> {
        let (cr3, cr4): (u64, u64);
        // SAFETY: reads of the control registers, in ring 0.
        unsafe {
            asm!("mov {}, cr3", out(reg) cr3, options(nomem, nostack));
            asm!("mov {}, cr4", out(reg) cr4, options(nomem, nostack));
        }
        (cr4 >> 12 & 1 == 0 && cr4 >> 23 & 1 == 0).then_some((cr3 & FRAME) as *mut u64)
    }

    /// Whether the processor has pages of 1 GB. Those of 2 MB every one has.
    fn big_pages() -> bool {
        let (most, d): (u32, u32);
        // SAFETY: as in `maker`; leaf 0x80000001 is asked for only if there is one.
        unsafe {
            asm!("push rbx", "cpuid", "pop rbx", inout("eax") 0x8000_0000u32 => most, out("ecx") _, out("edx") _);
            if most < 0x8000_0001 {
                return false;
            }
            asm!("push rbx", "cpuid", "pop rbx", inout("eax") 0x8000_0001u32 => _, out("ecx") _, out("edx") d);
        }
        d >> 26 & 1 == 1
    }

    /// The entry for `at` of a table, and what is in it.
    ///
    /// # Safety
    /// `table` is one of the processor's page tables, which the firmware maps to themselves.
    unsafe fn entry(table: *mut u64, at: u64, shift: u32) -> (*mut u64, u64) {
        // SAFETY: one of the 512 entries.
        unsafe {
            let e = table.add((at >> shift & 0x1ff) as usize);
            (e, e.read_volatile())
        }
    }

    /// Writes an entry of a page table, which the firmware may have write-protected, and has the processor
    /// forget what it remembers of the tables.
    ///
    /// # Safety
    /// `entry` is one of the processor's page tables', and nothing uses what it maps.
    unsafe fn set_entry(entry: *mut u64, to: u64) {
        // SAFETY: as the caller says. No interrupt comes between, and the protection is as before at the end.
        unsafe {
            asm!(
                "pushfq",
                "cli",
                "mov {old}, cr0",
                "mov {new}, {old}",
                "btr {new}, 16",
                "mov cr0, {new}",
                "mov qword ptr [{entry}], {to}",
                "mov cr0, {old}",
                "mov {new}, cr3",
                "mov cr3, {new}",
                "popfq",
                old = out(reg) _, new = out(reg) _, entry = in(reg) entry, to = in(reg) to,
            );
        }
    }

    /// How many new tables of 4 KB [`map`] needs at most for what the page tables lack of `room`. `None`: it
    /// cannot be added. Read only.
    pub fn tables_for(room: Range) -> Option<usize> {
        let top = tables()?;
        let gbs = (room.limit >> 30).checked_sub(room.base >> 30)? + 1;
        if room.limit >> physical_bits().min(47) != 0 || gbs as usize > GBS {
            return None;
        }
        for gb in room.base >> 30..=room.limit >> 30 {
            // SAFETY: the processor's tables, from the topmost down.
            unsafe {
                let (_, upper) = entry(top, gb << 30, 39);
                if upper == 0 {
                    continue;
                }
                if upper & PRESENT != PRESENT {
                    return None;
                }
                let (_, e) = entry((upper & FRAME) as *mut u64, gb << 30, 30);
                // What is there already stays as it is, so it has to be right as it is.
                let (first, last) = (room.base.max(gb << 30), room.limit.min((gb << 30) + 0x3fff_ffff));
                if e != 0 && !(first >> 21..=last >> 21).all(|m| mapped(first.max(m << 21))) {
                    return None;
                }
            }
        }
        Some(2 + if big_pages() { 0 } else { gbs as usize })
    }

    /// Adds what the processor's page tables lack of `room`, uncached. Only empty entries are written, so
    /// nothing that is there changes. `new` are the tables it takes for that.
    ///
    /// # Safety
    /// `new` are as many tables of 4 KB as [`tables_for`] said, all zeros, at a multiple of 4 KB, that stay;
    /// `room` is a place for cards that nothing uses.
    pub unsafe fn map(room: Range, new: *mut u64) -> Added {
        let mut added = Added { entries: [core::ptr::null_mut(); GBS + 2], n: 0 };
        let Some(top) = tables() else { return added };
        let (big, mut used) = (big_pages(), 0);
        let mut next = || {
            used += 1;
            // SAFETY: no more than `tables_for` counted.
            unsafe { new.add(512 * (used - 1)) }
        };
        // SAFETY: as the caller says; every table is filled before it is put in.
        unsafe {
            for gb in room.base >> 30..=room.limit >> 30 {
                let at = gb << 30;
                let (e, mut upper) = entry(top, at, 39);
                if upper == 0 {
                    upper = next() as u64 | PRESENT;
                    added.set(e, upper);
                }
                let (e, now) = entry((upper & FRAME) as *mut u64, at, 30);
                if now != 0 {
                    continue;
                }
                let part = if big {
                    at | WHOLE
                } else {
                    let table = next();
                    for i in 0..512 {
                        table.add(i).write_volatile(at | (i as u64) << 21 | WHOLE);
                    }
                    table as u64 | PRESENT
                };
                added.set(e, part);
            }
        }
        added
    }

    /// The entries that [`map`] wrote.
    pub struct Added {
        entries: [*mut u64; GBS + 2],
        n: usize,
    }

    impl Added {
        /// # Safety
        /// As for [`set_entry`]; the entry was empty.
        unsafe fn set(&mut self, entry: *mut u64, to: u64) {
            self.entries[self.n] = entry;
            self.n += 1;
            // SAFETY: as the caller says.
            unsafe { set_entry(entry, to) };
        }

        /// Empties them again, the last one first.
        ///
        /// # Safety
        /// Nothing uses the place any more.
        pub unsafe fn take_out(&self) {
            for &e in self.entries[..self.n].iter().rev() {
                // SAFETY: as the caller says; they were empty.
                unsafe { set_entry(e, 0) };
            }
        }
    }

    /// A dword of the configuration space of a function on bus 0, read where an AMD processor maps
    /// it in memory (MSR 0xc0010058: bit 0 on, bits 47:20 the base). The firmware's PCI I/O refuses
    /// offsets from 0x100 on for a function that is not PCI Express, as 00:18.0 is not.
    ///
    /// # Safety
    /// An AMD processor.
    pub unsafe fn amd_config(dev: u32, func: u32, offset: u32) -> Option<u32> {
        // SAFETY: as the caller says.
        let base = unsafe { msr(0xc001_0058) };
        let at = (base & 0x0000_ffff_fff0_0000) + u64::from(dev << 15 | func << 12 | offset);
        if base & 1 == 0 || !mapped(at) {
            return None;
        }
        // SAFETY: mapped, and reads of configuration space change nothing here.
        Some(unsafe { config_peek(at) })
    }

    /// A dword of configuration space where the processor has it in memory. AMD asks for a plain
    /// move through eax.
    ///
    /// # Safety
    /// `at` is mapped, and configuration space.
    pub unsafe fn config_peek(at: u64) -> u32 {
        let v: u32;
        // SAFETY: as the caller says.
        unsafe { asm!("mov eax, dword ptr [{}]", in(reg) at, out("eax") v, options(nostack, readonly, preserves_flags)) };
        v
    }

    /// Writes a dword of configuration space there.
    ///
    /// # Safety
    /// As for [`config_peek`], and the register may be written.
    pub unsafe fn config_poke(at: u64, v: u32) {
        // SAFETY: as the caller says.
        unsafe { asm!("mov dword ptr [{}], eax", "mfence", in(reg) at, in("eax") v, options(nostack, preserves_flags)) };
    }

    /// Reads a dword after every write before it has gone out.
    ///
    /// # Safety
    /// `at` is mapped and answers reads.
    pub unsafe fn peek(at: u64) -> u32 {
        // SAFETY: as the caller says.
        unsafe {
            asm!("mfence", options(nostack, preserves_flags));
            core::ptr::read_volatile(at as *const u32)
        }
    }

    /// Writes a dword and waits for it to go out.
    ///
    /// # Safety
    /// `at` is mapped, and nothing else uses it.
    pub unsafe fn poke(at: u64, v: u32) {
        // SAFETY: as the caller says.
        unsafe {
            core::ptr::write_volatile(at as *mut u32, v);
            asm!("mfence", options(nostack, preserves_flags));
        }
    }
}

/// The memory type the processor's MTRRs give `at` (0 uncached, 1 write-combined, 6 write-back).
/// Read only.
pub fn memory_type(at: u64) -> u8 {
    const FRAME: u64 = 0x000f_ffff_ffff_f000;
    // SAFETY: every x86-64 processor has the MTRR registers.
    unsafe {
        let default = msr(0x2ff);
        if default >> 11 & 1 == 0 {
            return 0;
        }
        let mut kind = None;
        for i in 0..(msr(0xfe) & 0xff) as u32 {
            let (base, mask) = (msr(0x200 + 2 * i), msr(0x201 + 2 * i));
            if mask >> 11 & 1 == 1 && at & mask & FRAME == base & mask & FRAME {
                let t = base as u8;
                // Uncached wins where ranges overlap.
                kind = Some(if kind == Some(0) { 0 } else { t });
            }
        }
        kind.unwrap_or(default as u8)
    }
}
