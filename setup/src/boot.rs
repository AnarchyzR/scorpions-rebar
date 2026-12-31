//! The PC's boot list: what its board starts, and in which order. The board keeps it itself (`BootOrder`
//! and an entry `Boot####` for each), and every installer of Windows and Linux writes there. Here
//! Scorpion's Rebar gets an entry of its own, so that the PC starts with the big window by itself.
//!
//! What keeps that from going wrong:
//!
//! - It is only offered where it can work: `Hurdle` has what is in the way.
//! - On a laptop only while Windows says that the graphics card stays awake, and once sleep is off.
//! - First comes one try, through `BootNext`: the board forgets that before it starts anything, so if the try
//!   hangs, the next start is as always. "Every time" is there only when the try came through.
//! - No entry of anybody else is changed, removed or moved past another.
//! - What is written is read again. If anything is not as it should be, all of it goes back.
//! - The start program looks at the clock: a start by itself soon after the last one goes to Windows as always.
//! - Taking it out removes this one entry, and leaves what others have changed since.
//!
//! The layout of all this: UEFI specification 2.10, 3.1 (boot manager) and 10.3 (device paths).

use crate::disks::Spot;
use crate::lang::join;
use crate::package::Package;
use crate::pc::Pc;
use crate::rest::{self, Rest};
use crate::setting::failed;
use crate::t;
use crate::targets::*;
use crate::win::*;
use std::ffi::c_void;

/// The entry's name in the boot list. The start program knows itself by it: a test compares them.
pub const NAME: &str = "Scorpion's Rebar";
/// What it starts: from the stick, or the partition.
const FILE: &str = r"\EFI\BOOT\BOOTX64.EFI";
/// The start program's note that the big window failed.
const FAILED: &str = "scorpions-rebar-failed.txt";
/// The report of the last start, and what goes below it when Windows runs with the big window: the start
/// program then does not take the next start, however soon it comes, for one after a hang.
pub const REPORT: &str = "scorpions-rebar.txt";
pub const WELL: &str = "Windows came up with the big window";
/// What this setup did, and the list as it was before that.
const NOTE: &str = r"SOFTWARE\Scorpions Rebar\Boot list";
const NOTES: &str = r"SOFTWARE\Scorpions Rebar";

/// Where the list is kept: in the board; in tests, in a made-up one. The errors are Windows' numbers.
pub trait Store {
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, u32>;
    /// Nothing in `data`: it goes.
    fn set(&self, name: &str, data: &[u8]) -> Result<(), u32>;
}

/// The board's own.
pub struct Board(());

/// EFI_GLOBAL_VARIABLE.
const GLOBAL: &str = "{8BE4DF61-93CA-11D2-AA0D-00E098032B8C}";
/// Kept without power, and there for the board and for Windows: as the specification asks of these.
const ATTRIBUTES: u32 = 7;

impl Board {
    /// For an administrator, on a PC that was started through UEFI.
    pub fn open() -> Option<Board> {
        unsafe {
            let mut token = std::ptr::null_mut();
            if OpenProcessToken(GetCurrentProcess(), 0x28, &mut token) == 0 {
                return None;
            }
            let token = Open(token);
            // One right, turned on.
            let mut right = [1u32, 0, 0, 2];
            if LookupPrivilegeValueW(std::ptr::null(), wide("SeSystemEnvironmentPrivilege").as_ptr(), right.as_mut_ptr().add(1).cast()) == 0 {
                return None;
            }
            let ok = AdjustTokenPrivileges(token.0, 0, right.as_ptr().cast(), 0, std::ptr::null_mut(), std::ptr::null_mut());
            // It says yes even when the account does not have the right.
            (ok != 0 && GetLastError() == 0).then_some(Board(()))
        }
    }
}

impl Store for Board {
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, u32> {
        let (name, guid, mut b) = (wide(name), wide(GLOBAL), vec![0u8; 4096]);
        loop {
            let len = unsafe { GetFirmwareEnvironmentVariableExW(name.as_ptr(), guid.as_ptr(), b.as_mut_ptr().cast(), b.len() as u32, std::ptr::null_mut()) };
            if len != 0 {
                b.truncate(len as usize);
                return Ok(Some(b));
            }
            match unsafe { GetLastError() } {
                // There, and nothing in it.
                0 => return Ok(Some(Vec::new())),
                203 => return Ok(None),
                122 if b.len() < 1 << 16 => b.resize(b.len() * 4, 0),
                e => return Err(e),
            }
        }
    }

    fn set(&self, name: &str, data: &[u8]) -> Result<(), u32> {
        let (name, guid) = (wide(name), wide(GLOBAL));
        let ok = unsafe { SetFirmwareEnvironmentVariableExW(name.as_ptr(), guid.as_ptr(), data.as_ptr().cast(), data.len() as u32, ATTRIBUTES) };
        if ok != 0 { Ok(()) } else { Err(unsafe { GetLastError() }) }
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetFirmwareEnvironmentVariableExW(name: *const u16, guid: *const u16, data: *mut c_void, len: u32, attributes: *mut u32) -> u32;
    fn SetFirmwareEnvironmentVariableExW(name: *const u16, guid: *const u16, data: *const c_void, len: u32, attributes: u32) -> BOOL;
    fn GetLastError() -> u32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn LookupPrivilegeValueW(system: *const u16, name: *const u16, luid: *mut c_void) -> BOOL;
    fn AdjustTokenPrivileges(token: HANDLE, none: BOOL, new: *const c_void, len: u32, old: *mut c_void, need: *mut u32) -> BOOL;
}

/// `Boot####`.
fn entry_name(number: u16) -> String {
    format!("Boot{number:04X}")
}

fn bytes(numbers: &[u16]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
}

fn utf16(s: &str) -> Vec<u8> {
    bytes(&wide(s))
}

/// The partition in a device path: its disk's signature, its number there, where it begins, how long it is.
fn hard_drive(s: &Spot) -> Vec<u8> {
    let kind = if s.gpt { 2 } else { 1 };
    [&[4, 1, 42, 0][..], &s.number.to_le_bytes(), &s.start.to_le_bytes(), &s.sectors.to_le_bytes(), &s.signature, &[kind, kind]].concat()
}

/// The whole entry (EFI_LOAD_OPTION): it is on, its name, the partition and the file on it. Nothing is
/// handed to the program: shim would take that for the name of another one to start.
pub fn entry(s: &Spot) -> Vec<u8> {
    let file = utf16(FILE);
    let path = [hard_drive(s), vec![4, 4], ((file.len() + 4) as u16).to_le_bytes().into(), file, vec![0x7f, 0xff, 4, 0]].concat();
    [1u32.to_le_bytes().into(), (path.len() as u16).to_le_bytes().into(), utf16(NAME), path].concat()
}

/// An entry of ours, whichever partition it is for: whether it is on, and its partition. A board may have
/// put the way to the disk before it.
fn ours(data: &[u8]) -> Option<(bool, &[u8])> {
    let name = utf16(NAME);
    let path = data.get(6..)?.strip_prefix(&name[..])?;
    let same = |w: &[u8]| w.eq_ignore_ascii_case(&utf16(FILE));
    if !path.windows(utf16(FILE).len()).any(same) {
        return None;
    }
    let at = path.windows(4).position(|w| w == [4, 1, 42, 0])?;
    Some((data[0] & 1 != 0, path.get(at..at + 42)?))
}

/// Whether both are ours, on, and for the same partition.
fn alike(a: &[u8], b: &[u8]) -> bool {
    matches!((ours(a), ours(b)), (Some((true, a)), Some((true, b))) if a == b)
}

/// The list as it is now.
struct List {
    order: Vec<u16>,
    /// What only the next start goes to, and what this start went to.
    next: Option<u16>,
    current: Option<u16>,
    /// This program's own, mostly one or none.
    ours: Vec<(u16, Vec<u8>)>,
    /// How many of the others in the order are there and on.
    others: usize,
}

fn unread(e: u32) -> String {
    failed(t!("The PC's boot list could not be read"), e as i32)
}

impl List {
    fn read(store: &dyn Store, root: isize) -> Result<List, String> {
        let numbers = |name: &str| -> Result<Option<Vec<u16>>, String> {
            let Some(b) = store.get(name).map_err(unread)? else { return Ok(None) };
            let all: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let twice = all.iter().enumerate().any(|(i, n)| all[..i].contains(n));
            if b.len() % 2 != 0 || all.is_empty() || all.len() > 128 || twice {
                return Err(t!("The PC's boot list looks strange, so it is left alone.").into());
            }
            Ok(Some(all))
        };
        let order = numbers("BootOrder")?.ok_or(t!("The PC's boot list looks strange, so it is left alone."))?;
        let one = |name| Ok::<_, String>(numbers(name)?.map(|n| n[0]));
        let mut l = List { order, next: one("BootNext")?, current: one("BootCurrent")?, ours: Vec::new(), others: 0 };
        let mut all = l.order.clone();
        all.extend([l.next, l.current, noted(root).map(|n| n.1)].into_iter().flatten());
        for (i, &n) in all.iter().enumerate() {
            if all[..i].contains(&n) {
                continue;
            }
            let Some(data) = store.get(&entry_name(n)).map_err(unread)? else { continue };
            if ours(&data).is_some() {
                l.ours.push((n, data));
            } else if l.order.contains(&n) && data.first().is_some_and(|b| b & 1 != 0) {
                l.others += 1;
            }
        }
        Ok(l)
    }

    fn is_ours(&self, number: u16) -> bool {
        self.ours.iter().any(|o| o.0 == number)
    }

    /// Everybody else's, in their order.
    fn without_ours(&self) -> Vec<u16> {
        self.order.iter().copied().filter(|n| !self.is_ours(*n)).collect()
    }

    /// A number that nothing has. An entry can be there without being in the order.
    fn free(&self, store: &dyn Store) -> Result<u16, String> {
        for n in 0..0x100 {
            let named = self.order.contains(&n) || self.next == Some(n) || self.current == Some(n);
            if !named && store.get(&entry_name(n)).map_err(unread)?.is_none() {
                return Ok(n);
            }
        }
        Err(t!("The PC's boot list has no room for another entry.").into())
    }
}

/// Changes that are made one after the other, with what was there before each.
struct Change<'a> {
    store: &'a dyn Store,
    before: Vec<(String, Option<Vec<u8>>)>,
}

impl Change<'_> {
    /// Writes this (`None`: it goes) if it is not there already, and reads it again.
    fn put(&mut self, name: &str, new: Option<&[u8]>) -> Result<(), String> {
        let old = self.store.get(name).map_err(unread)?;
        if old.as_deref() == new {
            return Ok(());
        }
        self.before.push((name.into(), old));
        self.store.set(name, new.unwrap_or(&[])).map_err(|e| failed(t!("The PC's boot list could not be changed"), e as i32))?;
        match self.store.get(name) {
            Ok(now) if now.as_deref() == new => Ok(()),
            Ok(_) => Err(t!("This PC's BIOS did not keep the change.").into()),
            Err(e) => Err(unread(e)),
        }
    }

    /// The last one first. Whether everything is as it was.
    fn undo(self) -> bool {
        let mut good = true;
        for (name, old) in self.before.into_iter().rev() {
            if self.store.get(&name) != Ok(old.clone()) {
                let _ = self.store.set(&name, old.as_deref().unwrap_or(&[]));
                good &= self.store.get(&name) == Ok(old);
            }
        }
        good
    }
}

/// All of it, or none.
fn carefully(store: &dyn Store, work: impl FnOnce(&mut Change) -> Result<(), String>) -> Result<(), String> {
    let mut c = Change { store, before: Vec::new() };
    work(&mut c).map_err(|e| {
        let after = if c.undo() {
            t!("Everything is as it was.")
        } else {
            t!("Putting the old list back failed as well. If the PC does not start Windows by itself now, pick \"Windows Boot Manager\" in the boot menu, and put it first in the BIOS setup.")
        };
        join(&[e.as_str(), after])
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Try = 1,
    EveryTime = 2,
}

/// What this setup did last, and which entry it is.
fn noted(root: isize) -> Option<(Step, u16)> {
    let k = Key::open(root, NOTE, false).ok()?;
    let n = |name| k.get(name).ok().flatten().and_then(|v| Some(u32::from_le_bytes(v.data[..].try_into().ok()?)));
    let step = match n("Step")? {
        1 => Step::Try,
        2 => Step::EveryTime,
        _ => return None,
    };
    Some((step, n("Entry")?.try_into().ok()?))
}

/// Notes it. `order`: the list as it was before the first change; it is there for people, as nothing
/// here needs it.
fn note(root: isize, step: Step, number: u16, order: Option<&[u16]>) -> Result<(), String> {
    let write = || -> Result<(), i32> {
        let k = Key::create(root, NOTE)?;
        k.set("Step", &Value::number(step as u32))?;
        k.set("Entry", &Value::number(number.into()))?;
        if let Some(o) = order {
            let text: Vec<String> = o.iter().map(|n| format!("{n:04X}")).collect();
            k.set("BootOrder before", &Value { kind: 1, data: utf16(&text.join(" ")) })?;
        }
        k.flush()
    };
    write().map_err(|e| failed(t!("What was there before could not be noted, so nothing was changed"), e))
}

fn forget(root: isize) {
    remove_key(root, NOTE);
    remove_empty_key(root, NOTES);
}

/// Makes the entry, at the end of the list, and has only the next start go to it.
pub fn try_once(store: &dyn Store, root: isize, entry: &[u8]) -> Result<(), String> {
    let l = List::read(store, root)?;
    if l.others == 0 {
        return Err(t!("The PC's boot list has nothing else that the PC could start, so nothing was changed.").into());
    }
    if l.next.is_some_and(|n| !l.is_ours(n)) {
        return Err(t!("Another program has chosen what the PC starts next. Restart it once, then try again. Nothing was changed.").into());
    }
    let number = match l.ours.first() {
        Some(o) => o.0,
        None => l.free(store)?,
    };
    note(root, Step::Try, number, Some(&l.without_ours()))?;
    let mut order = l.without_ours();
    order.push(number);
    let done = carefully(store, |c| {
        // One is enough: an older one, of another stick, goes.
        for o in l.ours.iter().filter(|o| o.0 != number) {
            c.put(&entry_name(o.0), None)?;
        }
        c.put(&entry_name(number), Some(entry))?;
        c.put("BootOrder", Some(&bytes(&order)))?;
        c.put("BootNext", Some(&number.to_le_bytes()))
    });
    if done.is_err() && l.ours.is_empty() {
        forget(root);
    }
    done
}

/// Puts the entry first, with everybody else's behind it as they are.
pub fn every_time(store: &dyn Store, root: isize, entry: &[u8]) -> Result<(), String> {
    let l = List::read(store, root)?;
    let Some((number, there)) = l.ours.iter().find(|o| alike(&o.1, entry)).or(l.ours.first()) else {
        return Err(t!("The entry of the try is gone from the PC's boot list. Nothing was changed.").into());
    };
    if l.others == 0 {
        return Err(t!("The PC's boot list has nothing else that the PC could start, so nothing was changed.").into());
    }
    let order = [vec![*number], l.without_ours()].concat();
    carefully(store, |c| {
        if !alike(there, entry) {
            c.put(&entry_name(*number), Some(entry))?;
        }
        c.put("BootOrder", Some(&bytes(&order)))?;
        if l.next == Some(*number) {
            c.put("BootNext", None)?;
        }
        note(root, Step::EveryTime, *number, None)
    })
}

/// Takes it out of the list, and leaves everything else there as it is now.
pub fn take_out(store: &dyn Store, root: isize) -> Result<(), String> {
    let l = List::read(store, root)?;
    let rest = l.without_ours();
    carefully(store, |c| {
        if l.next.is_some_and(|n| l.is_ours(n)) {
            c.put("BootNext", None)?;
        }
        // Never an empty list: then it only names an entry that is gone.
        if rest.is_empty() { Ok(()) } else { c.put("BootOrder", Some(&bytes(&rest))) }
    })?;
    // Out of the order, it starts nothing any more: that is not put back.
    let mut c = Change { store, before: Vec::new() };
    for (n, _) in &l.ours {
        c.put(&entry_name(*n), None).map_err(|e| join(&[t!("The PC no longer starts with it by itself. Only its entry is still there, and does nothing:"), &e]))?;
    }
    forget(root);
    Ok(())
}

/// How it is with this program's entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    /// There is none.
    Out,
    /// The next start goes to it, once.
    Waits,
    /// This Windows was started by the try, and the big window is open.
    Worked,
    /// The try is over, and this Windows was not started by it, or without the big window.
    Missed,
    /// It is the first. `through`: this Windows was started by it.
    First { through: bool },
    /// It was the first, and something else is now.
    Behind,
    /// It is for a stick or partition that is not in the PC now.
    Elsewhere,
}

/// `here`: the entries for the sticks and partitions in the PC. `open`: Windows runs with the big window.
pub fn now(store: &dyn Store, root: isize, here: &[Vec<u8>], open: bool) -> Result<Now, String> {
    let l = List::read(store, root)?;
    let first = l.ours.iter().find(|o| here.iter().any(|h| ours(h).unwrap().1 == ours(&o.1).unwrap().1));
    Ok(match first {
        None if l.ours.is_empty() => Now::Out,
        None => Now::Elsewhere,
        Some((n, _)) if l.next == Some(*n) => Now::Waits,
        Some((n, data)) if l.order[0] == *n && ours(data).unwrap().0 => Now::First { through: l.current == Some(*n) },
        // Tried, or put first and then moved behind: "Every time" was clicked, or it was not.
        Some(_) if noted(root).is_some_and(|n| n.0 == Step::EveryTime) => Now::Behind,
        Some((n, _)) if l.current == Some(*n) && open => Now::Worked,
        Some(_) => Now::Missed,
    })
}

/// What is in the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hurdle {
    /// The list cannot be read, or is no list.
    List,
    /// There is more than one stick or partition with it, and none of them is picked in the list.
    Several,
    /// This one does not have the files of this setup: older ones know nothing of a start by itself.
    Files(char),
    /// Secure Boot is on, and this one is for Secure Boot off.
    Secure(char),
    /// Where the partition is could not be found in the disk's table as a board would.
    Partition(char),
    /// A laptop's card that Windows may switch off.
    Card,
    /// This Windows runs without the big window, or it failed the last time.
    Window,
    /// Windows' Fast Startup: a part of Windows sleeps when the PC is switched off.
    Fast,
    /// This laptop still goes to sleep.
    Sleep(Rest),
}

/// A stick or partition with the program on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub letter: char,
    pub title: String,
    pub entry: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Boot {
    pub now: Now,
    pub hurdle: Option<Hurdle>,
    pub place: Option<Place>,
    pub fast: bool,
    /// BitLocker or device encryption on Windows' drive.
    pub encrypted: bool,
    /// Windows runs with the big window.
    pub open: bool,
    pub laptop: bool,
    /// With more than one stick or partition, and no entry for any: how it is with each.
    pub several: Vec<One>,
}

/// One of several sticks and partitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct One {
    pub letter: char,
    pub place: Option<Place>,
    pub hurdle: Option<Hurdle>,
}

/// What the button beside the line does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Nothing: it cannot be clicked.
    Not,
    Try,
    /// Another try, or out of the list, as the person picks. The entry is only there because the big window
    /// was open once, so it does not have to be open now, and nobody needs the boot menu for it.
    Again,
    EveryTime,
    /// The same, after something else was put first, or out of the list, as the person picks: some BIOSes put
    /// Windows first at every start, and then it does not help to do it again.
    FirstAgain,
    TakeOut,
    /// Says how to turn Fast Startup off.
    HowFast,
    /// Says how to turn sleep off.
    HowSleep(Rest),
}

impl Act {
    /// Whether its question has a second answer: out of the list.
    pub fn or_out(self) -> bool {
        matches!(self, Act::Again | Act::FirstAgain)
    }
}

impl Boot {
    /// The same for the stick or partition that is picked in the list, if there are several.
    pub fn with(self, picked: Option<char>) -> Boot {
        match self.several.iter().find(|o| Some(o.letter) == picked).cloned() {
            Some(o) => Boot { place: o.place, hurdle: o.hurdle, ..self },
            None => self,
        }
    }

    pub fn act(&self) -> Act {
        match (self.now, self.hurdle) {
            (Now::Out | Now::Worked | Now::Missed | Now::Behind, Some(Hurdle::Fast)) => Act::HowFast,
            (Now::Out | Now::Worked | Now::Missed | Now::Behind, Some(Hurdle::Sleep(rest))) => Act::HowSleep(rest),
            (Now::Out, Some(_)) => Act::Not,
            (Now::Out, None) => Act::Try,
            (Now::Worked, None) => Act::EveryTime,
            (Now::Missed, None) => Act::Again,
            (Now::Behind, None) => Act::FirstAgain,
            _ => Act::TakeOut,
        }
    }

    /// Whether the entry is for this drive: newer files on it are no reason to explain the start from it
    /// again, and what the button does comes next.
    pub fn goes_on(&self, letter: char) -> bool {
        self.now != Now::Out && self.place.as_ref().is_some_and(|p| p.letter == letter)
    }
}

/// What the PC says beside the list itself.
pub struct Around<'a> {
    /// Windows runs with the big window.
    pub open: bool,
    /// Fast Startup is on.
    pub fast: bool,
    /// Whether a laptop's card surely stays awake; `None` where this setup cannot keep it awake.
    pub card: Option<bool>,
    pub rest: Rest,
    /// Where a disk's partition is in its table.
    pub spot: &'a dyn Fn(u32, u64) -> Option<Spot>,
    /// What a drive has on it: which start files, if they are this setup's own, and the note of a failure.
    pub files: &'a dyn Fn(char) -> (Option<Package>, bool),
}

impl Around<'_> {
    pub fn read() -> Self {
        let cards: Vec<(String, u64)> = crate::setting::present("{4d36e968-e325-11ce-bfc1-08002be10318}")
            .into_iter()
            .map(|id| {
                let biggest = crate::setting::windows(&id).into_iter().max().unwrap_or(0);
                (id, biggest)
            })
            .collect();
        Around {
            open: open(&cards),
            fast: fast(registry_number),
            card: crate::awake::surely(LOCAL_MACHINE, &crate::awake::cards()),
            rest: rest::read(),
            spot: &crate::disks::spot,
            files: &|letter| on_it(&format!("{letter}:\\")),
        }
    }
}

/// Whether a graphics card has a big window now: NVIDIA's if there is one, as the graphics inside a
/// processor can have a window of their own.
pub fn open(cards: &[(String, u64)]) -> bool {
    let of = |maker: &str| cards.iter().filter(|c| c.0.to_uppercase().starts_with(&format!("PCI\\VEN_{maker}&"))).map(|c| c.1).collect::<Vec<_>>();
    let nvidia = of("10DE");
    let count = if nvidia.is_empty() { [of("1002"), of("8086")].concat() } else { nvidia };
    count.iter().any(|w| *w > 256 * MB)
}

/// Notes below the report in this folder that Windows came up, once. Without a report there is nothing to
/// say.
pub fn well(root: &str) -> Result<(), String> {
    let path = format!("{root}{REPORT}");
    let Ok(text) = std::fs::read(&path) else { return Ok(()) };
    if text.windows(WELL.len()).any(|w| w == WELL.as_bytes()) {
        return Ok(());
    }
    let add = |mut f: std::fs::File| std::io::Write::write_all(&mut f, format!("\r\n{WELL}.\r\n").as_bytes()).and_then(|()| f.sync_all());
    std::fs::OpenOptions::new().append(true).open(&path).and_then(add).map_err(|e| format!("{path}: {e}"))
}

/// What is in this folder, for [`Around::files`].
pub fn on_it(root: &str) -> (Option<Package>, bool) {
    (package(root), std::fs::exists(format!("{root}{FAILED}")).unwrap_or(false))
}

fn package(root: &str) -> Option<Package> {
    let (_, p) = Package::on_stick(&std::fs::read(format!("{root}READ ME FIRST.txt")).ok()?)?;
    let starts = |f: &&crate::package::File| f.path.to_lowercase().ends_with(".efi");
    p.files().iter().filter(starts).all(|f| std::fs::read(format!("{root}{}", f.path)).is_ok_and(|b| b == f.data)).then_some(p)
}

/// How it is on this PC. `None`: nothing to say about it. It only reads.
pub fn look(store: &dyn Store, root: isize, disks: &[Disk], targets: &[Target], pc: &Pc, around: &Around) -> Option<Boot> {
    let mut all = Vec::new();
    for t in targets {
        let Action::Update { letter } = t.action else { continue };
        let part = disks.iter().filter(|d| d.number == t.disk).flat_map(|d| &d.parts).find(|p| p.volume.as_ref().is_some_and(|v| v.letter == letter));
        let Some(part) = part else { continue };
        let wrong = match (around.files)(letter) {
            (None, _) => Some(Hurdle::Files(letter)),
            (Some(Package::Plain), _) if pc.secure_boot => Some(Hurdle::Secure(letter)),
            (_, true) => Some(Hurdle::Window),
            _ => None,
        };
        all.push(match (around.spot)(t.disk, part.offset) {
            Some(s) => One { letter, place: Some(Place { letter, title: t.title.clone(), entry: entry(&s) }), hurdle: wrong },
            None => One { letter, place: None, hurdle: wrong.or(Some(Hurdle::Partition(letter))) },
        });
    }
    let here: Vec<Vec<u8>> = all.iter().filter_map(|o| Some(o.place.as_ref()?.entry.clone())).collect();
    let answer = |now, hurdle, place| {
        Some(Boot { now, hurdle, place, fast: around.fast, encrypted: pc.encrypted, open: around.open, laptop: pc.laptop, several: Vec::new() })
    };
    // A laptop's card that nothing here can keep awake: a start by itself is not for that.
    let not_here = all.is_empty() || pc.laptop && around.card.is_none();
    let now = match now(store, root, &here, around.open) {
        Ok(Now::Out) if not_here => return None,
        Ok(now) => now,
        Err(_) if not_here => return None,
        Err(_) => return answer(Now::Out, Some(Hurdle::List), None),
    };
    // What else is in the way, for one that is there.
    let further = |o: &One| {
        let mut hurdle = o.hurdle;
        if o.place.is_none() {
            return hurdle;
        }
        // Before the window: until then it is better not to open it.
        if pc.laptop && around.card != Some(true) && matches!(hurdle, None | Some(Hurdle::Window)) {
            hurdle = Some(Hurdle::Card);
        }
        // Behind another one, or after the try, it is not there to be open.
        if hurdle.is_none() && !around.open && !matches!(now, Now::Behind | Now::Missed) {
            hurdle = Some(Hurdle::Window);
        }
        if hurdle.is_none() && around.fast {
            hurdle = Some(Hurdle::Fast);
        }
        if hurdle.is_none() && pc.laptop && around.rest.any() {
            hurdle = Some(Hurdle::Sleep(around.rest));
        }
        hurdle
    };
    for o in &mut all {
        o.hurdle = further(o);
    }
    if now == Now::Out && all.len() > 1 {
        // What is in the way of every one of them comes before the choice.
        let same = all[0].hurdle.filter(|h| all.iter().all(|o| o.hurdle == Some(*h)));
        return answer(now, same.or(Some(Hurdle::Several)), None).map(|b| Boot { several: all, ..b });
    }
    // The one with the entry, or the only one.
    let list = List::read(store, root).ok()?;
    let mine = |o: &One| o.place.as_ref().is_some_and(|p| list.ours.iter().any(|l| ours(&l.1).unwrap().1 == ours(&p.entry).unwrap().1));
    let one = all.iter().find(|o| mine(o)).or(all.first().filter(|_| now == Now::Out));
    answer(now, one.and_then(|o| o.hurdle), one.and_then(|o| o.place.clone()))
}

/// Does what the button says, or what the person picked instead. `boot`: how it is right now.
pub fn work(store: &dyn Store, root: isize, boot: &Boot, act: Act, well: &dyn Fn(char) -> Result<(), String>) -> Result<(), String> {
    if act != boot.act() && !(boot.act().or_out() && act == Act::TakeOut) {
        return Ok(());
    }
    let entry = boot.place.as_ref().map(|p| &p.entry[..]);
    if let (Act::Try | Act::Again | Act::EveryTime, Some(p), true) = (act, &boot.place, boot.open) {
        well(p.letter)?;
    }
    match (act, entry) {
        (Act::Try | Act::Again, Some(e)) => try_once(store, root, e),
        (Act::EveryTime | Act::FirstAgain, Some(e)) => every_time(store, root, e),
        (Act::TakeOut, _) => take_out(store, root),
        _ => Ok(()),
    }
}

/// The question before that.
pub fn question(boot: &Boot) -> String {
    let place = boot.place.as_ref().map_or("", |p| &p.title);
    let mut text = match boot.act() {
        Act::Try => t!(
            "Try it once?\n\n{0}\n\nWindows and Linux have an entry in the PC's boot list, and Scorpion's Rebar gets one too, at the end. No other entry is changed. Only the next start goes to it: after 10 seconds the big window comes by itself. One long beep means it is open, two short ones that it is not. Many PCs have no speaker for that.\n\nIf Windows does not come up then, hold the power button until the PC is off and switch it on again: it starts as always.",
            place
        ),
        Act::Again => t!(
            "Try it once more?\n\n{0}\n\nYes: the next start goes to it by itself, once, without the boot menu. After 10 seconds the big window comes. If Windows does not come up then, hold the power button until the PC is off and switch it on again: it starts as always.\n\nNo: its entry goes out of the PC's boot list. Pick this if Windows did not come up at the last try.",
            place
        ),
        Act::EveryTime => t!(
            "Start with the big window every time?\n\n{0}\n\nIts entry goes to the top of the PC's boot list, and Windows' stays behind it. Every start then goes straight to Windows with the big window, without a menu. One long beep means it is open, two short ones that it is not. Many PCs have no speaker for that: Scorpion's Rebar Games says it too. With two systems on the PC, the menu still comes. Without the stick or partition, the PC starts Windows directly.\n\nHold N while the PC starts for Windows as always, or the space bar for the menu.\n\nIf a start goes wrong, switch the PC off and on again: the menu comes, press N there. If you switch it off and on once more, it starts Windows as always by itself.\n\nThis stays until you click \"Take it out\" here.",
            place
        ),
        Act::FirstAgain => t!(
            "Put it first again?\n\n{0}\n\nYes: it goes to the top of the PC's boot list again. An update of Windows can put something else there, and so can the BIOS. No other entry is changed.\n\nNo: its entry goes out of the list. Pick this if you have put it first before and it did not stay there: some BIOSes put Windows first at every start. Then put the stick's or partition's \"UEFI:\" line first in the BIOS setup instead.",
            place
        ),
        _ => t!("Take Scorpion's Rebar out of the PC's boot list?\n\nOnly its own entry goes. The PC then starts as it did before. With the boot menu, you can still start with the big window.").into(),
    };
    let starts = matches!(boot.act(), Act::Try | Act::Again | Act::EveryTime | Act::FirstAgain);
    if boot.laptop && starts {
        text += "\n\n";
        text += t!(
            "This is a laptop, and nobody has tried this on one yet. Do not let it sleep while the big window is open: in the Start menu, pick Shut down or Restart, never Sleep or Hibernate. A start less than 10 minutes after the last one goes to Windows as always by itself, as there may have been a blue screen. After a new NVIDIA driver, open this setup and look whether the card still stays awake."
        );
    }
    if boot.encrypted && starts {
        text += "\n\n";
        text += t!("Windows' drive is encrypted: have your BitLocker recovery key ready, Windows may ask for it.");
    }
    text
}

/// When it is done.
pub fn done(act: Act) -> &'static str {
    match act {
        Act::Try | Act::Again => t!("The try is set. Restart the PC without the boot menu, and leave the stick in. Then open this setup again: it says whether it worked."),
        Act::EveryTime | Act::FirstAgain => t!("From the next start on, the PC starts with the big window by itself."),
        _ => t!("It is out of the PC's boot list."),
    }
}

pub fn how_fast() -> &'static str {
    t!(
        "Windows' Fast Startup puts a part of Windows to sleep when you shut the PC down, and wakes it at the next start. Nobody has tried yet how that goes with the big window, so it has to be off first.\n\nTo turn it off, open the Control Panel: Hardware and Sound, Power Options, \"Choose what the power buttons do\", \"Change settings that are currently unavailable\". Take the tick away at \"Turn on fast startup\" and save. Then click \"Look again\" here."
    )
}

/// What the button "How?" says.
pub fn how(act: Act) -> Option<String> {
    match act {
        Act::HowFast => Some(how_fast().into()),
        Act::HowSleep(rest) => Some(rest::how(rest)),
        _ => None,
    }
}

/// A made-up board, for tests and for a look at the window: it can fail in the ways a real one can.
#[cfg(any(test, debug_assertions))]
#[derive(Default)]
pub struct MadeUp {
    pub vars: std::cell::RefCell<std::collections::BTreeMap<String, Vec<u8>>>,
    /// What was written, one after the other.
    pub written: std::cell::RefCell<Vec<String>>,
    /// The write after this many others goes wrong, and so do those after it if `all`.
    pub trouble: std::cell::Cell<Option<(usize, Trouble)>>,
    pub all: std::cell::Cell<bool>,
    pub unreadable: std::cell::Cell<bool>,
}

#[cfg(any(test, debug_assertions))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    Refuses,
    /// It says yes, and keeps what it had.
    Forgets,
    /// It says yes, and keeps half of it.
    Garbles,
    /// It says no, and has written it.
    Lies,
}

#[cfg(any(test, debug_assertions))]
impl Store for MadeUp {
    fn get(&self, name: &str) -> Result<Option<Vec<u8>>, u32> {
        if self.unreadable.get() { Err(5) } else { Ok(self.vars.borrow().get(name).cloned()) }
    }

    fn set(&self, name: &str, data: &[u8]) -> Result<(), u32> {
        self.written.borrow_mut().push(name.into());
        let mut kept = data.to_vec();
        let mut answer = Ok(());
        match self.trouble.get() {
            Some((0, t)) => {
                if !self.all.get() {
                    self.trouble.set(None);
                }
                match t {
                    Trouble::Refuses => return Err(1450),
                    Trouble::Forgets => return Ok(()),
                    Trouble::Garbles => kept.truncate(data.len() / 2),
                    Trouble::Lies => answer = Err(1450),
                }
            }
            Some((n, t)) => self.trouble.set(Some((n - 1, t))),
            None => {}
        }
        match kept.is_empty() {
            true => _ = self.vars.borrow_mut().remove(name),
            false => _ = self.vars.borrow_mut().insert(name.into(), kept),
        }
        answer
    }
}

#[cfg(any(test, debug_assertions))]
impl MadeUp {
    /// A board with these in its list, each by its name, and no way to anything of theirs.
    pub fn with(entries: &[(u16, &str)]) -> MadeUp {
        let m = MadeUp::default();
        for (n, name) in entries {
            m.vars.borrow_mut().insert(entry_name(*n), [&[1, 0, 0, 0, 4, 0][..], &utf16(name), &[0x7f, 0xff, 4, 0]].concat());
        }
        m.vars.borrow_mut().insert("BootOrder".into(), bytes(&entries.iter().map(|e| e.0).collect::<Vec<_>>()));
        m
    }

    /// The PC starts, as the specification says: what `BootNext` names, which is gone then, or the first of the
    /// list that is there, on, and `works`. The entry it started.
    pub fn restart(&self, works: impl Fn(&[u8]) -> bool) -> u16 {
        let mut vars = self.vars.borrow_mut();
        let numbers = |b: Option<Vec<u8>>| b.unwrap_or_default().chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>();
        let next = numbers(vars.remove("BootNext"));
        let all = [next, numbers(vars.get("BootOrder").cloned())].concat();
        let n = *all.iter().find(|n| vars.get(&entry_name(**n)).is_some_and(|e| e[0] & 1 != 0 && works(e))).expect("the PC starts something");
        vars.insert("BootCurrent".into(), n.to_le_bytes().into());
        n
    }
}
