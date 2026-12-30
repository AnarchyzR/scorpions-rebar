//! Windows switches a laptop's graphics card off when nothing uses it. The big window can get lost then,
//! and a blue screen follows (NvStrapsReBar's issues #69 and #82). A card is only switched off when all of
//! its parts sleep, its sound part too, and NVIDIA's sound driver lets that sleep after 4 seconds. With
//! that time at 0 it never does, and the card stays on: mvildosolae found that this ends the blue screens,
//! and two more people said so. It costs battery.
//!
//! From 1.4.6 on, that driver is said to ignore the 0 and to let the card sleep as before (a tool for Asus
//! laptops found it with 1.4.6.3: Pieloth/Asus-G713PV-fix-media-powersettings, release 1.17.0). So there it
//! is a week. And whatever a driver does: after the restart, `now` asks Windows whether the sound part is
//! really awake.
//!
//! What the two values mean: Microsoft's "Audio Device Class Inactivity Timer Implementation".

use crate::setting::Setting;
pub use crate::setting::{Card, State, names, state};
use crate::setting::{asleep, waits_for_restart};
use crate::t;
use crate::win::*;

/// Seconds without a sound until the sound part sleeps, on battery and on mains; 0 is never.
pub const NAMES: [&str; 2] = ["ConservationIdleTime", "PerformanceIdleTime"];

/// The first version of NVIDIA's sound driver that may not take 0 for never.
const NO_NEVER: [u32; 3] = [1, 4, 6];
/// In its place. In milliseconds it still fits into 31 bits, should a driver count in them.
const WEEK: u32 = 7 * 24 * 60 * 60;

const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
const SOUND: &str = r"hdaudio\func_01&ven_10de";
/// Windows' own driver for any maker's sound part: it is there if NVIDIA's was left out. The two values
/// are Windows' and not NVIDIA's idea, so it has them as well, and 0 is never for it.
const WINDOWS: &str = r"hdaudio\func_01";

const SETTING: Setting = Setting {
    class: "{4d36e96c-e325-11ce-bfc1-08002be10318}",
    below: "PowerSettings",
    names: &NAMES,
    on: |d| if d.windows { seconds(0) } else { never(&d.version) },
    // Windows' own never sleeps on mains by itself, only on battery.
    plain: |d| if d.windows { [30, 0] } else { [4, 4] }.map(|n| Some(seconds(n))).into(),
    saved: r"SOFTWARE\Scorpions Rebar\NVIDIA sound",
    made_for: |id| id.to_lowercase().starts_with(SOUND).then(|| SOUND.into()),
    windows: Some(WINDOWS),
    no_driver: || t!("Windows has no driver key for this card."),
};

/// As the sound driver has them: four bytes, not a number.
pub fn seconds(n: u32) -> Value {
    Value { kind: 3, data: n.to_le_bytes().into() }
}

/// The time that keeps the sound part awake with this version of NVIDIA's driver, `1.4.5.7`.
pub fn never(version: &str) -> Value {
    let version: Option<Vec<u32>> = version.split('.').map(|n| n.parse().ok()).collect();
    seconds(if version.is_some_and(|v| v[..] < NO_NEVER[..]) { 0 } else { WEEK })
}

/// The cards of NVIDIA's that the program on the stick knows, from GTX 10 on: a test
/// compares it with the list there.
pub fn needs(id: &str) -> bool {
    let id = id.to_uppercase();
    let device = id.strip_prefix("PCI\\VEN_10DE&DEV_").and_then(|r| u16::from_str_radix(r.get(..4)?, 16).ok());
    device.is_some_and(|d| d >= 0x1b00)
}

/// The sound parts of such a card, if this is a laptop and their driver is NVIDIA's or Windows' own; they
/// go by the card's name. It only reads.
pub fn cards() -> Vec<Card> {
    if !laptop() {
        return Vec::new();
    }
    let display = Setting { class: DISPLAY, ..SETTING };
    let Some((name, ..)) = display.present(needs).into_iter().next() else { return Vec::new() };
    let sounds = SETTING.present(|id| id.to_lowercase().starts_with(SOUND));
    sounds.iter().map(|(_, id, key)| card(LOCAL_MACHINE, &name, id, key)).filter(|c| c.state != State::NoDriver).collect()
}

/// A card as Windows tells of it: its name, its sound part's place and driver's key.
pub fn card(root: isize, name: &str, id: &str, key: &str) -> Card {
    SETTING.card(root, name, id, key)
}

/// Whether the maker says that this PC is a laptop or a tablet.
pub fn laptop() -> bool {
    #[link(name = "powrprof")]
    unsafe extern "system" {
        fn PowerDeterminePlatformRoleEx(version: u32) -> i32;
    }
    matches!(unsafe { PowerDeterminePlatformRoleEx(2) }, 2 | 8)
}

/// Keeps them awake or lets them sleep again, from the next restart on.
pub fn switch(root: isize, cards: &[Card], on: bool) -> Result<(), String> {
    SETTING.switch(root, cards, on)
}

/// How it is with a laptop's card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    /// Windows may switch it off.
    Off,
    /// It is set, and counts from the next restart.
    Waits,
    Awake,
    /// It is set, and the sound part sleeps all the same: this driver does something else. If that is
    /// Windows' own, NVIDIA's may do better.
    Asleep { windows: bool },
}

/// How it is now, as Windows says.
pub fn now(root: isize, cards: &[Card]) -> Option<Now> {
    now_with(root, cards, |id| asleep(id) == Some(true))
}

/// The same with somebody else's word for which of them sleep.
pub fn now_with(root: isize, cards: &[Card], sleeps: impl Fn(&str) -> bool) -> Option<Now> {
    Some(match state(cards)? {
        State::On if waits_for_restart(root) => Now::Waits,
        State::On => match cards.iter().find(|c| sleeps(&c.id)) {
            Some(c) => Now::Asleep { windows: c.windows },
            None => Now::Awake,
        },
        _ => Now::Off,
    })
}

/// Whether they surely stay awake: it is set, it counts, and Windows says that they are awake now. `None`
/// if there is nothing to set.
pub fn surely(root: isize, cards: &[Card]) -> Option<bool> {
    surely_with(root, cards, asleep)
}

/// The same with somebody else's word for how each of them is; `None` where Windows does not say.
pub fn surely_with(root: isize, cards: &[Card], sleeps: impl Fn(&str) -> Option<bool>) -> Option<bool> {
    let now = now_with(root, cards, |id| sleeps(id) != Some(false))?;
    Some(now == Now::Awake)
}

/// The question before that. `windows`: the driver is Windows' own.
pub fn question(names: &str, on: bool, windows: bool) -> String {
    if on {
        let known = if windows {
            t!("NVIDIA's sound driver is not installed, so this sets Windows' own. Nobody has tried that on a real laptop yet: open this setup again after the restart, and it says whether the card stays awake.")
        } else {
            t!("Users of a similar tool say that it helps, and it kept the card of a first laptop awake.")
        };
        t!(
            "Keep the graphics card awake?\n\n{0}\n\nWindows switches this card off when nothing uses it. The big window can get lost then, and Windows crashes with a blue screen. This sets two values of the card's sound driver in Windows' registry, so that the card stays on. What was there is noted, and \"Let it sleep\" here puts it back.\n\nThe battery will not last as long: one user saw the card take up to 15 watts. {1} It counts from the next restart.",
            names,
            known
        )
    } else {
        t!(
            "Let the graphics card sleep again?\n\n{0}\n\nThe two values in Windows' registry go back to what they were before. It counts from the next restart. With the big window, Windows can crash with a blue screen again then.",
            names
        )
    }
}

/// When it is done.
pub fn done(on: bool) -> &'static str {
    if on {
        t!(
            "The card stays awake from the next restart on. Open this program again then: it checks whether that works with your driver.\n\nIf Windows has trouble: start it without the stick, open this program again and click \"Let it sleep\"."
        )
    } else {
        t!("The card can sleep again from the next restart on.")
    }
}

/// A made-up laptop's card in a registry of its own.
#[cfg(any(test, debug_assertions))]
pub fn made_up(root: isize, number: &str, name: &str, matching: &str, version: &str) -> Card {
    let id = format!("HDAUDIO\\FUNC_01&VEN_10DE&DEV_0092&SUBSYS_1A582002&REV_1001\\5&2283F625&0&{number}");
    SETTING.made_up(root, number, &id, name, matching, version)
}
