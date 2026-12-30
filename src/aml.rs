//! ACPI's own language, as much of it as this program's tables for the system need, and the firmware's way to
//! take such a table. They are in memory alone, and gone with the next restart.

use crate::card::MAX;
use crate::report::Out;
use crate::uefi::*;
use core::ffi::c_void;
use core::fmt::Write;
use core::ptr::null_mut;

pub const LOCAL0: &[u8] = &[0x60];
pub const STORE: u8 = 0x70;
pub const DECREMENT: u8 = 0x76;
pub const AND: u8 = 0x7b;
pub const OR: u8 = 0x7d;
pub const BOTH: u8 = 0x90;
pub const NOT: u8 = 0x92;
pub const EQUAL: u8 = 0x93;
pub const METHOD: u8 = 0x14;
pub const IF: u8 = 0xa0;
pub const WHILE: u8 = 0xa2;

/// A table, put together from the inside: a block is written, then its length before it.
pub struct Aml {
    b: [u8; 512],
    n: usize,
    pub full: bool,
}

impl Aml {
    pub const NEW: Aml = Aml { b: [0; 512], n: 0, full: false };

    pub fn code(&self) -> &[u8] {
        &self.b[..self.n]
    }

    pub fn put(&mut self, bytes: &[u8]) -> &mut Aml {
        match self.b.get_mut(self.n..self.n + bytes.len()) {
            Some(room) => {
                room.copy_from_slice(bytes);
                self.n += bytes.len();
            }
            None => self.full = true,
        }
        self
    }

    pub fn number(&mut self, v: u32) -> &mut Aml {
        self.put(&[0x0c]).put(&v.to_le_bytes())
    }

    /// The length counts itself: one byte up to 63, else two, the low four bits in the first.
    pub fn block(&mut self, op: &[u8], inside: impl FnOnce(&mut Aml)) {
        self.put(op);
        let start = self.n;
        inside(self);
        let len = self.n - start;
        let (head, n) = if len < 63 { ([len as u8 + 1, 0], 1) } else { ([0x40 | (len + 2) as u8 & 0xf, ((len + 2) >> 4) as u8], 2) };
        self.put(&head[..n]);
        if !self.full {
            self.b[start..self.n].rotate_right(n);
        }
    }

    /// Adds to what there is already at a path from the root: at least two names.
    pub fn scope(&mut self, path: &[[u8; 4]], inside: impl FnOnce(&mut Aml)) {
        self.block(&[0x10], |t| {
            t.put(b"\\");
            match path.len() {
                2 => t.put(&[0x2e]),
                n => t.put(&[0x2f, n as u8]),
            };
            path.iter().for_each(|n| _ = t.put(n));
            inside(t);
        });
    }

    /// A few registers in memory, and names for them.
    pub fn registers(&mut self, name: &[u8; 4], at: u32, len: u8, access: u8, fields: &[(&[u8; 4], u8)]) {
        self.put(&[0x5b, 0x80]).put(name).put(&[0]).number(at).put(&[0x0a, len]);
        self.block(&[0x5b, 0x81], |t| {
            t.put(name).put(&[access]);
            for (field, bits) in fields {
                t.put(*field).put(&[*bits]);
            }
        });
    }

    /// The head of an SSDT; [`Aml::end`] puts the length and the sum in.
    pub fn head(&mut self, name: &[u8; 8]) {
        self.put(b"SSDT").put(&[0; 4]).put(&[2, 0]).put(b"WALLSY").put(name).put(&1u32.to_le_bytes()).put(b"WLSY").put(&1u32.to_le_bytes());
    }

    pub fn end(&mut self) {
        self.b[4..8].copy_from_slice(&(self.n as u32).to_le_bytes());
        self.b[9] = self.code().iter().fold(0, |s, &b| s.wrapping_sub(b));
    }
}

/// What the firmware took, to take it back.
pub struct Tables {
    acpi: *mut AcpiTable,
    keys: [usize; MAX],
    n: usize,
}

impl Tables {
    pub const NONE: Tables = Tables { acpi: null_mut(), keys: [0; MAX], n: 0 };

    /// Hands the firmware a table, at most [`MAX`] of them: the firmware's status, or why it is not even asked.
    ///
    /// # Safety
    /// `st` is the firmware's.
    pub unsafe fn add(&mut self, st: &SystemTable, t: &Aml) -> Result<Status, &'static str> {
        // SAFETY: as the caller says; the firmware copies the table.
        unsafe {
            if self.acpi.is_null() {
                let mut p: *mut c_void = null_mut();
                if ((*st.boot).locate_protocol)(&ACPI_TABLE, null_mut(), &mut p) != 0 || p.is_null() {
                    return Err("this BIOS takes no table");
                }
                self.acpi = p.cast();
            }
            let mut key = 0;
            let status = ((*self.acpi).install)(self.acpi, t.code().as_ptr().cast(), t.n, &mut key);
            if status == 0 {
                self.keys[self.n] = key;
                self.n += 1;
            }
            Ok(status)
        }
    }

    /// `what` the tables are for, in the report.
    ///
    /// # Safety
    /// The firmware still has the PC.
    pub unsafe fn take_back(&self, out: &mut Out, what: &str) {
        for &key in &self.keys[..self.n] {
            // SAFETY: the firmware's protocol, and a key it gave.
            let status = unsafe { ((*self.acpi).uninstall)(self.acpi, key) };
            let _ = writeln!(out, "{what}: the table was taken back: status {status:#x}");
        }
    }
}
