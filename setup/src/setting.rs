//! Values of a driver in Windows' registry that this project sets when the person says so: for the right
//! device, with what was there noted, and put back again. `amd.rs` and `awake.rs` say which values.

use crate::lang::join;
use crate::t;
use crate::win::*;
use std::ffi::c_void;
use std::ptr::null_mut;

/// Windows' list of drivers, by class. Each device has a numbered key of its own in it: often 0000, but
/// not on a PC that had another card before, or has two.
const DRIVERS: &str = r"SYSTEM\CurrentControlSet\Control\Class";
/// There while a change waits for the restart it counts from: Windows forgets this key then.
const WAITS: &str = r"SOFTWARE\Scorpions Rebar waits for a restart";
/// Behind a value's name in the note: there was no such value.
const ABSENT: &str = " was not there";
/// In the note, if it is of what was in Windows' own driver. Without it, it is of the maker's.
const OF_WINDOWS: &str = "from Windows' own driver";

/// A setting: a few values of one driver.
pub struct Setting {
    /// The driver's class in that list.
    pub class: &'static str,
    /// Where the values are, behind the driver's key.
    pub below: &'static str,
    pub names: &'static [&'static str],
    /// What each of them is when the setting is on, with this driver, and what they are as it comes.
    pub on: fn(&Driver) -> Value,
    pub plain: fn(&Driver) -> Values,
    /// What was there before, one key for each card. Only an administrator can write there.
    pub saved: &'static str,
    /// How the device begins that the driver's key has to be for, by the card's id.
    pub made_for: fn(&str) -> Option<String>,
    /// The same of Windows' own driver for all devices of the kind, if it has these values too.
    pub windows: Option<&'static str>,
    pub no_driver: fn() -> &'static str,
}

/// A card's driver, as Windows notes it in the driver's key.
pub struct Driver {
    pub version: String,
    /// It is Windows' own for all devices of the kind, not the maker's.
    pub windows: bool,
}

/// A card that needs a setting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    /// `PCI\VEN_1002&DEV_67DF&SUBSYS_...`: this card in this slot.
    pub id: String,
    /// Its driver's key: `{4d36e968-...}\0001`.
    pub key: String,
    /// The setting is one of Windows' own driver here, as the maker's is not installed.
    pub windows: bool,
    pub state: State,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    On,
    Off,
    /// The maker's driver is not installed yet: there is nothing to set.
    NoDriver,
}

/// Several cards as one: what is left to do counts first.
pub fn state(cards: &[Card]) -> Option<State> {
    [State::Off, State::NoDriver, State::On].into_iter().find(|s| cards.iter().any(|c| c.state == *s))
}

/// `Radeon RX 580 Series`, or two of them.
pub fn names(cards: &[Card]) -> String {
    let mut names: Vec<&str> = cards.iter().map(|c| c.name.as_str()).collect();
    names.dedup();
    names.into_iter().map(String::from).reduce(|a, b| t!("{0} and {1}", a, b)).unwrap_or_default()
}

/// What went wrong, with Windows' number for it.
pub fn failed(what: &str, code: i32) -> String {
    t!("{0} (Windows' error {1}).", what, code)
}

pub type Values = Vec<Option<Value>>;

impl Setting {
    /// A card as Windows tells of it: its name, its place, its driver's key.
    pub fn card(&self, root: isize, name: &str, id: &str, key: &str) -> Card {
        let mut c = Card { name: name.trim().into(), id: id.into(), key: key.into(), windows: false, state: State::NoDriver };
        if let Ok((k, driver)) = self.key(root, &c, false) {
            let on = (self.on)(&driver);
            let is_on = self.names.iter().all(|n| k.get(n).ok().flatten().as_ref() == Some(&on));
            (c.windows, c.state) = (driver.windows, if is_on { State::On } else { State::Off });
        }
        c
    }

    /// The key with the values, of exactly this card, and whose driver it is. Never another card's:
    /// Windows notes in each driver's key which device it is for, and it has to be this one, or all of
    /// the kind where that driver has the values too.
    fn key(&self, root: isize, card: &Card, write: bool) -> Result<(Key, Driver), String> {
        let number = card.key.to_lowercase().strip_prefix(self.class).and_then(|n| n.strip_prefix('\\')).map(str::to_string);
        if !number.is_some_and(|n| n.len() == 4 && n.bytes().all(|b| b.is_ascii_digit())) {
            return Err(t!("Windows has no driver key for this card.").into());
        }
        let path = format!("{DRIVERS}\\{}", card.key);
        let unopened = |e| failed(t!("The driver's key could not be opened"), e);
        let key = Key::open(root, &path, write).map_err(unopened)?;
        let text = |name| key.get(name).ok().flatten().map(|v| v.text().to_lowercase()).unwrap_or_default();
        let device = text("MatchingDeviceId");
        let driver = Driver { version: text("DriverVersion"), windows: self.windows == Some(device.as_str()) };
        if !(self.made_for)(&card.id).is_some_and(|w| driver.windows || device.starts_with(&w)) {
            return Err((self.no_driver)().into());
        }
        let key = if self.below.is_empty() { key } else { Key::open(root, &format!("{path}\\{}", self.below), write).map_err(unopened)? };
        Ok((key, driver))
    }

    fn saved_path(&self, card: &Card) -> String {
        format!("{}\\{}", self.saved, card.id.replace('\\', "#"))
    }

    fn read(&self, key: &Key) -> Result<Values, String> {
        self.names.iter().map(|n| key.get(n).map_err(|e| failed(t!("The driver's values could not be read"), e))).collect()
    }

    /// Writes all of them (`None`: no such value) and reads them again. If that goes wrong, all are
    /// put back as they were.
    fn write(&self, key: &Key, new: &Values, before: &Values) -> Result<(), String> {
        let put = |all: &Values| -> Result<(), i32> {
            for (v, n) in all.iter().zip(self.names) {
                match v {
                    Some(v) => key.set(n, v)?,
                    None => key.remove(n)?,
                }
            }
            key.flush()
        };
        let result = put(new).map_err(|e| failed(t!("The driver's values could not be changed"), e)).and_then(|()| {
            if self.read(key)? == *new { Ok(()) } else { Err(t!("Windows did not keep the driver's values.").into()) }
        });
        result.map_err(|e| match put(before) {
            Ok(()) => join(&[e.as_str(), t!("Everything is as it was.")]),
            Err(_) => join(&[e.as_str(), t!("Putting the old values back failed as well.")]),
        })
    }

    /// Turns the setting on for this card, from the next restart on.
    pub fn turn_on(&self, root: isize, card: &Card) -> Result<(), String> {
        let (key, driver) = self.key(root, card, true)?;
        let before = self.read(&key)?;
        let on = Some((self.on)(&driver));
        if before.iter().all(|v| *v == on) {
            return Ok(());
        }
        // First what was there. A value that is on already but was noted as something else before is
        // this program's own, from a try that was cut short. What was noted of another driver than the
        // one that is there now, NVIDIA's or Windows' own, counts for nothing.
        let unnoted = |e| failed(t!("What was there before could not be noted, so nothing was changed"), e);
        let saved = Key::create(root, &self.saved_path(card)).map_err(unnoted)?;
        let note = || -> Result<(), i32> {
            let same = saved.get(OF_WINDOWS)?.is_some() == driver.windows;
            for (v, n) in before.iter().zip(self.names) {
                let absent = format!("{n}{ABSENT}");
                let noted = saved.get(n)?.is_some() || saved.get(&absent)?.is_some();
                if *v == on && noted && same {
                    continue;
                }
                match v {
                    Some(v) => {
                        saved.set(n, v)?;
                        saved.remove(&absent)?;
                    }
                    None => {
                        saved.set(&absent, &Value::number(1))?;
                        saved.remove(n)?;
                    }
                }
            }
            if driver.windows { saved.set(OF_WINDOWS, &Value::number(1))? } else { saved.remove(OF_WINDOWS)? }
            saved.flush()
        };
        note().map_err(unnoted)?;
        self.write(&key, &vec![on; self.names.len()], &before)
    }

    /// Puts back what was there before. Without a note of it (somebody set the values by hand, or the
    /// note is of another driver), they become what the driver comes with.
    pub fn turn_off(&self, root: isize, card: &Card) -> Result<(), String> {
        let (key, driver) = self.key(root, card, true)?;
        let before = self.read(&key)?;
        let noted = || -> Result<Option<Values>, i32> {
            let Ok(saved) = Key::open(root, &self.saved_path(card), false) else { return Ok(None) };
            if saved.get(OF_WINDOWS)?.is_some() != driver.windows {
                return Ok(None);
            }
            self.names.iter().map(|n| saved.get(n)).collect::<Result<_, _>>().map(Some)
        };
        let noted = noted().map_err(|e| failed(t!("The note of what was there before could not be read"), e))?;
        let old = noted.unwrap_or_else(|| (self.plain)(&driver));
        self.write(&key, &old, &before)?;
        // The note is used up. Where it stays, it does no harm: the next one takes its place.
        remove_key(root, &self.saved_path(card));
        remove_empty_key(root, self.saved);
        remove_empty_key(root, self.saved.rsplit_once('\\').unwrap().0);
        Ok(())
    }

    /// Turns it on or off for all of them, and says what went wrong with which.
    pub fn switch(&self, root: isize, cards: &[Card], on: bool) -> Result<(), String> {
        let mut wrong = Vec::new();
        for c in cards.iter().filter(|c| c.state == if on { State::Off } else { State::On }) {
            match if on { self.turn_on(root, c) } else { self.turn_off(root, c) } {
                // Only a hint for the games' window: without it, nothing else is different.
                Ok(()) => _ = Key::create(root, "SOFTWARE").and_then(|_| Key::create_until_restart(root, WAITS)),
                Err(e) => wrong.push(format!("{}: {e}", c.name)),
            }
        }
        if wrong.is_empty() { Ok(()) } else { Err(wrong.join("\n\n")) }
    }

    /// The devices of this class that are in the PC now and fit: name, id and driver's key. It only reads.
    pub fn present(&self, fits: impl Fn(&str) -> bool) -> Vec<(String, String, String)> {
        present(self.class)
            .into_iter()
            .filter(|id| fits(id))
            .filter_map(|id| {
                let mut dev = 0;
                if unsafe { CM_Locate_DevNodeW(&mut dev, wide(&id).as_ptr(), 0) } != 0 {
                    return None;
                }
                Some((property(dev, 1), id, property(dev, 0xa)))
            })
            .collect()
    }

    /// A made-up card in a registry of its own, as Windows has them.
    #[cfg(any(test, debug_assertions))]
    pub fn made_up(&self, root: isize, number: &str, id: &str, name: &str, matching: &str, version: &str) -> Card {
        let key = format!("{}\\{number}", self.class);
        let k = Key::create(root, &format!("{DRIVERS}\\{key}")).unwrap();
        for (n, text) in [("MatchingDeviceId", matching), ("DriverVersion", version)] {
            k.set(n, &Value { kind: 1, data: text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() }).unwrap();
        }
        if !self.below.is_empty() {
            let k = Key::create(root, &format!("{DRIVERS}\\{key}\\{}", self.below)).unwrap();
            let driver = Driver { version: version.into(), windows: self.windows.is_some_and(|w| w.eq_ignore_ascii_case(matching)) };
            for (n, v) in self.names.iter().zip((self.plain)(&driver)) {
                if let Some(v) = v {
                    k.set(n, &v).unwrap();
                }
            }
        }
        self.card(root, name, id, &key)
    }
}

/// Whether one was switched since Windows started: until the next restart, the driver does as before.
pub fn waits_for_restart(root: isize) -> bool {
    Key::open(root, WAITS, false).is_ok()
}

/// The change counts already: the PC was restarted, or the card's driver alone.
pub fn restarted(root: isize) {
    remove_key(root, WAITS);
}

/// Stops a device's driver and starts it again, as a restart of the PC does, but with the card's window as
/// it is. Windows is told to stop it only until the next restart of the PC, so that heals what goes wrong
/// here. The error is Windows' number: of the call, or the device's problem code.
pub fn restart_driver(id: &str) -> Result<(), u32> {
    const STARTED: u32 = 8;
    let mut dev = 0;
    unsafe {
        let r = CM_Locate_DevNodeW(&mut dev, wide(id).as_ptr(), 0);
        if r != 0 {
            return Err(r);
        }
        // 4: no windows of Windows' own. Without 8, it is not for longer than until the next restart.
        let stopped = CM_Disable_DevNode(dev, 4);
        // Always on again, whatever the first call said.
        let mut r = CM_Enable_DevNode(dev, 0);
        let mut problem = 0;
        for _ in 0..40 {
            let mut status = 0;
            if CM_Get_DevNode_Status(&mut status, &mut problem, dev, 0) == 0 && status & STARTED != 0 {
                return if stopped == 0 { Ok(()) } else { Err(stopped) };
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            if r != 0 {
                r = CM_Enable_DevNode(dev, 0);
            }
        }
        Err(if r != 0 { r } else { problem })
    }
}

/// Whether Windows let this device go to sleep: `None` if it does not say. It only asks Windows, which
/// wakes nothing.
pub fn asleep(id: &str) -> Option<bool> {
    let (mut dev, mut kind, mut b, mut len) = (0, 0, [0u32; 16], 64);
    unsafe {
        if CM_Locate_DevNodeW(&mut dev, wide(id).as_ptr(), 0) != 0 {
            return None;
        }
        // CM_POWER_DATA: its size, then the state: 1 is D0, awake, and 2 to 4 are D1 to D3.
        if CM_Get_DevNode_Registry_PropertyW(dev, 0x1f, &mut kind, b.as_mut_ptr().cast(), &mut len, 0) != 0 || len < 8 {
            return None;
        }
    }
    match b[1] {
        1 => Some(false),
        2..=4 => Some(true),
        _ => None,
    }
}

/// The devices of a class that are in the PC now.
pub fn present(class: &str) -> Vec<String> {
    let filter = wide(class);
    let mut len = 0;
    unsafe {
        if CM_Get_Device_ID_List_SizeW(&mut len, filter.as_ptr(), 0x300) != 0 {
            return Vec::new();
        }
        let mut list = vec![0u16; len as usize];
        if CM_Get_Device_ID_ListW(filter.as_ptr(), list.as_mut_ptr(), len, 0x300) != 0 {
            return Vec::new();
        }
        list.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
    }
}

/// 1: the name its driver gave it. 0xa: its driver's key.
fn property(dev: u32, what: u32) -> String {
    let mut b = [0u16; 300];
    let mut len = 600;
    unsafe { CM_Get_DevNode_Registry_PropertyW(dev, what, null_mut(), b.as_mut_ptr().cast(), &mut len, 0) };
    narrow(&b)
}

/// The sizes of a device's memory windows in bytes, as Windows has set them up: the ordinary ones and
/// the large ones.
pub fn windows(id: &str) -> Vec<u64> {
    let mut sizes = Vec::new();
    unsafe {
        let (mut dev, mut conf) = (0, 0);
        if CM_Locate_DevNodeW(&mut dev, wide(id).as_ptr(), 0) != 0 || CM_Get_First_Log_Conf(&mut conf, dev, 2) != 0 {
            return sizes;
        }
        for kind in [1, 7] {
            let mut at = conf;
            loop {
                let mut next = 0;
                let r = CM_Get_Next_Res_Des(&mut next, at, kind, null_mut(), 0);
                if at != conf {
                    CM_Free_Res_Des_Handle(at);
                }
                if r != 0 {
                    break;
                }
                let mut len = 0;
                CM_Get_Res_Des_Data_Size(&mut len, next, 0);
                let mut b = vec![0u8; len as usize];
                if CM_Get_Res_Des_Data(next, b.as_mut_ptr().cast(), len, 0) == 0 && b.len() >= 24 {
                    let n = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
                    sizes.push(n(16).saturating_sub(n(8)).saturating_add(1));
                }
                at = next;
            }
        }
        CM_Free_Log_Conf_Handle(conf);
    }
    sizes
}

#[link(name = "cfgmgr32")]
unsafe extern "system" {
    fn CM_Get_Device_ID_List_SizeW(len: *mut u32, filter: *const u16, flags: u32) -> u32;
    fn CM_Get_Device_ID_ListW(filter: *const u16, list: *mut u16, len: u32, flags: u32) -> u32;
    fn CM_Locate_DevNodeW(dev: *mut u32, id: *const u16, flags: u32) -> u32;
    fn CM_Get_DevNode_Registry_PropertyW(dev: u32, what: u32, kind: *mut u32, data: *mut c_void, len: *mut u32, flags: u32) -> u32;
    fn CM_Disable_DevNode(dev: u32, flags: u32) -> u32;
    fn CM_Enable_DevNode(dev: u32, flags: u32) -> u32;
    fn CM_Get_DevNode_Status(status: *mut u32, problem: *mut u32, dev: u32, flags: u32) -> u32;
    fn CM_Get_First_Log_Conf(conf: *mut usize, dev: u32, flags: u32) -> u32;
    fn CM_Get_Next_Res_Des(next: *mut usize, at: usize, kind: u32, found: *mut u32, flags: u32) -> u32;
    fn CM_Get_Res_Des_Data_Size(len: *mut u32, at: usize, flags: u32) -> u32;
    fn CM_Get_Res_Des_Data(at: usize, data: *mut c_void, len: u32, flags: u32) -> u32;
    fn CM_Free_Res_Des_Handle(at: usize) -> u32;
    fn CM_Free_Log_Conf_Handle(conf: usize) -> u32;
}
