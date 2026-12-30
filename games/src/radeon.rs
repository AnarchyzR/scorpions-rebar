//! AMD's cards. Their driver has no switch for each game, but one for all, Smart Access Memory. Since
//! version 1.4 of AMD's interface no other program can turn it (the call for that only answers "not
//! supported"): it is read here, and turned by the person in AMD Software. The older cards need the
//! setting that the setup knows, and that one can be turned here as well: `amd.rs`.
//!
//! The interface is the one AMD publishes (ADLX, `amdadlx64.dll`, part of its driver). The places of
//! the functions are from AMD's headers (github.com/GPUOpen-LibrariesAndSDKs/ADLX, MIT): the same ones
//! in all versions from 1.0 to 2.0.

use crate::amd::{self, State};
use crate::switch::Level;
use crate::sys::{GetProcAddress, LoadLibraryExW};
use crate::win::{HANDLE, wide};
use std::ffi::{CStr, c_char, c_void};
use std::ptr::null_mut;
use std::sync::Mutex;

/// Smart Access Memory, as AMD's driver tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sam {
    On,
    Off,
    /// The driver says that this card or this PC cannot have it.
    No,
}

/// How this card's window is turned on and off, for all games at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// By the person, in AMD Software.
    Software,
    /// By the setting of `amd.rs`, from the next restart on: RX 400, RX 500, RX Vega, Radeon VII.
    Setting(State),
    /// Not at all: Intel's driver uses it for its Arc cards whenever it is there.
    Itself,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Radeon {
    pub way: Way,
    /// `None`: the driver did not say.
    pub sam: Option<Sam>,
    /// The setting was turned since Windows started, so the driver still does as before.
    pub waits: bool,
}

impl Radeon {
    /// What stands for one of Intel's Arc cards, which has no switch either.
    pub const ARC: Radeon = Radeon { way: Way::Itself, sam: None, waits: false };

    /// `root`: where Windows keeps the setting.
    pub fn read(root: isize, device: u16, cards: &[amd::Card]) -> Radeon {
        let way = if amd::needs(device) { Way::Setting(amd::state(cards).unwrap_or(State::NoDriver)) } else { Way::Software };
        Radeon { way, sam: smart_access(device), waits: way != Way::Software && amd::waits_for_restart(root) }
    }

    /// What the games have now; `None` where that is not certain.
    pub fn level(&self) -> Option<Level> {
        match (self.way, self.sam) {
            _ if self.waits => None,
            (Way::Itself, _) => Some(Level::On),
            (Way::Setting(State::On), _) | (Way::Software, Some(Sam::On)) => Some(Level::On),
            (Way::Setting(_), _) | (Way::Software, Some(Sam::Off)) => Some(Level::Off),
            (Way::Software, _) => None,
        }
    }
}

/// A card of its own, by its device number, and not the graphics inside a processor. Those have other
/// numbers, and no memory of their own.
pub fn is_card(device: u16) -> bool {
    matches!(device, 0x6600..=0x6fff | 0x7300..=0x7fff)
}

/// The same for Intel's Arc cards, also those the stick does not know: for laptops, and the Pro ones.
pub fn is_arc(device: u16) -> bool {
    matches!(device, 0x5690..=0x56bf | 0xe200..=0xe2ff)
}

/// Asks AMD's driver about the card with this device number.
fn smart_access(device: u16) -> Option<Sam> {
    // Windows' own folder only, where AMD's driver puts it.
    let dll = unsafe { LoadLibraryExW(wide("amdadlx64.dll").as_ptr(), null_mut(), 0x800) };
    if dll.is_null() { None } else { ask(dll, device) }
}

/// Calls the function at this place in one of AMD's objects; `None` if it does not succeed. The first
/// three of AMD's answers are good ones: done, was so already, was started already.
macro_rules! call {
    ($o:expr, $place:expr $(, $a:expr => $t:ty)*) => {{
        let o: *mut c_void = $o;
        unsafe {
            let functions = *o.cast::<*const *const c_void>();
            let f: unsafe extern "system" fn(*mut c_void $(, $t)*) -> i32 = std::mem::transmute(*functions.add($place));
            (0..=2).contains(&f(o $(, $a)*)).then_some(())
        }
    }};
}

/// One of AMD's objects, given back at the end.
struct Object(*mut c_void);

impl Object {
    /// The one that the function at this place gives.
    fn from(o: *mut c_void, place: usize) -> Option<Object> {
        let mut new = null_mut();
        call!(o, place, &mut new => *mut *mut c_void)?;
        Object::some(new)
    }

    fn some(o: *mut c_void) -> Option<Object> {
        (!o.is_null()).then_some(Object(o))
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        let _ = call!(self.0, 1);
    }
}

/// Asks this copy of AMD's interface. It is started and ended each time: turning Smart Access Memory
/// restarts AMD's driver.
pub fn ask(dll: HANDLE, device: u16) -> Option<Sam> {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _one = ONE_AT_A_TIME.lock();
    let function = |name: &CStr| {
        let f = unsafe { GetProcAddress(dll, name.as_ptr().cast()) };
        (!f.is_null()).then_some(f)
    };
    unsafe {
        let version: unsafe extern "C" fn(*mut u64) -> i32 = std::mem::transmute(function(c"ADLXQueryFullVersion")?);
        let start: unsafe extern "C" fn(u64, *mut *mut c_void) -> i32 = std::mem::transmute(function(c"ADLXInitialize")?);
        let end: unsafe extern "C" fn() -> i32 = std::mem::transmute(function(c"ADLXTerminate")?);
        let (mut v, mut system) = (0, null_mut());
        // The first number of its version says whether the places are still the ones known here.
        if version(&mut v) != 0 || !matches!(v >> 48, 1 | 2) || !(0..=2).contains(&start(v, &mut system)) {
            return None;
        }
        let answer = if system.is_null() { None } else { of_system(system, device) };
        end();
        answer
    }
}

fn of_system(system: *mut c_void, device: u16) -> Option<Sam> {
    let card = find(&Object::from(system, 1)?, device)?;
    let tuning = Object::from(system, 8)?;
    // The newer part of it, from version 1.2 on.
    let mut newer = null_mut();
    call!(tuning.0, 2, wide("IADLXGPUTuningServices1").as_ptr() => *const u16, &mut newer => *mut *mut c_void)?;
    let newer = Object::some(newer)?;
    let mut sam = null_mut();
    call!(newer.0, 18, card.0 => *mut c_void, &mut sam => *mut *mut c_void)?;
    let sam = Object::some(sam)?;
    let truth = |place: usize| {
        let mut b = 0u8;
        call!(sam.0, place, &mut b => *mut u8).map(|()| b != 0)
    };
    Some(match truth(3)? {
        false => Sam::No,
        true if truth(4)? => Sam::On,
        true => Sam::Off,
    })
}

/// The card with this device number in AMD's list; without one, the only card of its own there.
fn find(list: &Object, device: u16) -> Option<Object> {
    // The only function here that gives a number, and not an answer.
    let count = unsafe {
        let functions = *list.0.cast::<*const *const c_void>();
        let size: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*functions.add(3));
        size(list.0)
    };
    let mut own = Vec::new();
    for i in 0..count.min(16) {
        let mut card = null_mut();
        if call!(list.0, 11, i => u32, &mut card => *mut *mut c_void).is_none() {
            continue;
        }
        let Some(card) = Object::some(card) else { continue };
        let mut id: *const c_char = std::ptr::null();
        let _ = call!(card.0, 9, &mut id => *mut *const c_char);
        let id = if id.is_null() { String::new() } else { unsafe { CStr::from_ptr(id) }.to_string_lossy().to_uppercase() };
        if id.contains(&format!("DEV_{device:04X}")) {
            return Some(card);
        }
        let mut kind = 0;
        // 2: not inside the processor.
        if call!(card.0, 5, &mut kind => *mut i32).is_some() && kind == 2 {
            own.push(card);
        }
    }
    if own.len() == 1 { own.pop() } else { None }
}
