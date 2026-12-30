//! Whether a laptop still goes to sleep: by itself, by its lid or by a button. The card forgets the big window
//! in sleep, and for a laptop there is no fix yet. Whoever picks the stick in the boot menu has just read that;
//! with a start that shows nothing, nobody does. So that is only offered once sleep is off.
//!
//! It only reads Windows' power settings; the person changes them.

use crate::t;

/// What still puts it to sleep, or into hibernation, on battery or on mains.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rest {
    /// After a while without anybody.
    pub alone: bool,
    pub lid: bool,
    /// The power or the sleep button.
    pub button: bool,
}

/// What the laptop has: Windows hides the settings of what is not there, so they must not count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Has {
    pub power: bool,
    pub sleep: bool,
    pub lid: bool,
    /// It can sleep at all, S1 to S3 or Modern Standby.
    pub sleeps: bool,
    /// It can go straight into hibernation when nobody is there. With Modern Standby it only does from sleep.
    pub hibernates: bool,
}

/// Windows' settings (`powercfg /aliases`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    /// STANDBYIDLE: seconds, 0 is never.
    After,
    /// HIBERNATEIDLE, the same.
    Hibernate,
    /// LIDACTION and the buttons': 0 nothing, 1 sleep, 2 hibernate, 3 shut down, 4 the screen off.
    Lid,
    Power,
    Sleep,
}

impl Rest {
    pub fn any(self) -> bool {
        self != Rest::default()
    }

    /// From what Windows says for a setting on battery (`true`) and on mains.
    pub fn of(has: Has, value: impl Fn(Setting, bool) -> Option<u32>) -> Rest {
        let either = |s, counts: &dyn Fn(u32) -> bool| [true, false].iter().any(|b| value(s, *b).is_some_and(counts));
        let ends = |s| either(s, &|v| v == 1 && has.sleeps || v == 2);
        Rest {
            alone: has.sleeps && either(Setting::After, &|v| v != 0) || has.hibernates && either(Setting::Hibernate, &|v| v != 0),
            lid: has.lid && ends(Setting::Lid),
            button: has.power && ends(Setting::Power) || has.sleep && ends(Setting::Sleep),
        }
    }
}

/// How it is on this PC, with the power plan it uses now.
pub fn read() -> Rest {
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[link(name = "powrprof")]
    unsafe extern "system" {
        fn GetPwrCapabilities(out: *mut u8) -> u8;
        fn PowerGetActiveScheme(root: isize, scheme: *mut *mut Guid) -> u32;
        fn PowerReadACValueIndex(root: isize, scheme: *const Guid, group: *const Guid, setting: *const Guid, value: *mut u32) -> u32;
        fn PowerReadDCValueIndex(root: isize, scheme: *const Guid, group: *const Guid, setting: *const Guid, value: *mut u32) -> u32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(p: *mut Guid) -> *mut Guid;
    }
    const SLEEP: Guid = Guid(0x238c_9fa8, 0x0aad, 0x41ed, [0x83, 0xf4, 0x97, 0xbe, 0x24, 0x2c, 0x8f, 0x20]);
    const BUTTONS: Guid = Guid(0x4f97_1e89, 0xeebd, 0x4455, [0xa8, 0xde, 0x9e, 0x59, 0x04, 0x0e, 0x73, 0x47]);
    // SYSTEM_POWER_CAPABILITIES, 76 bytes: one for each thing, first the buttons and the lid, then S1 to S5
    // and the file for hibernation; Modern Standby is the 21st.
    let mut c = [0u8; 256];
    if unsafe { GetPwrCapabilities(c.as_mut_ptr()) } == 0 {
        return Rest::default();
    }
    let on = |i: usize| c[i] != 0;
    let has = Has { power: on(0), sleep: on(1), lid: on(2), sleeps: on(3) || on(4) || on(5) || on(20), hibernates: on(6) && on(8) && !on(20) };
    let mut scheme = std::ptr::null_mut();
    if unsafe { PowerGetActiveScheme(0, &mut scheme) } != 0 || scheme.is_null() {
        return Rest::default();
    }
    let rest = Rest::of(has, |s, battery| {
        let (group, setting) = match s {
            Setting::After => (SLEEP, Guid(0x29f6_c1db, 0x86da, 0x48c5, [0x9f, 0xdb, 0xf2, 0xb6, 0x7b, 0x1f, 0x44, 0xda])),
            Setting::Hibernate => (SLEEP, Guid(0x9d78_15a6, 0x7ee4, 0x497e, [0x88, 0x88, 0x51, 0x5a, 0x05, 0xf0, 0x23, 0x64])),
            Setting::Lid => (BUTTONS, Guid(0x5ca8_3367, 0x6e45, 0x459f, [0xa2, 0x7b, 0x47, 0x6b, 0x1d, 0x01, 0xc9, 0x36])),
            Setting::Power => (BUTTONS, Guid(0x7648_efa3, 0xdd9c, 0x4e3e, [0xb5, 0x66, 0x50, 0xf9, 0x29, 0x38, 0x62, 0x80])),
            Setting::Sleep => (BUTTONS, Guid(0x9699_6bc0, 0xad50, 0x47ec, [0x92, 0x3b, 0x6f, 0x41, 0x87, 0x4d, 0xd9, 0xeb])),
        };
        let read = if battery { PowerReadDCValueIndex } else { PowerReadACValueIndex };
        let mut v = 0;
        (unsafe { read(0, scheme, &group, &setting, &mut v) } == 0).then_some(v)
    });
    unsafe { LocalFree(scheme) };
    rest
}

/// Why it has to be off, and how.
pub fn how(rest: Rest) -> String {
    let ways = [(rest.alone, t!("by itself, after a while")), (rest.lid, t!("when you close the lid")), (rest.button, t!("with its power or sleep button"))];
    let ways: Vec<String> = ways.iter().filter(|w| w.0).map(|w| format!("- {}", w.1)).collect();
    t!(
        "This laptop still goes to sleep:\n{0}\n\nIn sleep the card forgets the big window, and the screen can stay black until you hold the power button. There is no fix for that on laptops yet, so sleep has to be off first.\n\nOpen the Control Panel: Hardware and Sound, Power Options. At \"Choose what closing the lid does\", pick \"Do nothing\" or \"Shut down\" for the lid and the buttons. At \"Change when the computer sleeps\", set \"Put the computer to sleep\" to \"Never\". Do both for battery and for plugged in, then click \"Look again\" here. If it still says so: \"Change advanced power settings\", Sleep, \"Hibernate after\", to \"Never\" too.\n\nWith \"Do nothing\", the laptop stays on when you close it: do not put it into a bag like that, it gets hot.",
        ways.join("\n")
    )
}
