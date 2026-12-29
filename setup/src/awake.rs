//! Windows switches a laptop's graphics card off when nothing uses it. The big window can get lost then,
//! and a blue screen follows (NvStrapsReBar's issues #69 and #82). A card is only switched off when all of
//! its parts sleep, its sound part too, and NVIDIA's sound driver lets that sleep after 4 seconds. With
//! that time at 0 it never does, and the card stays on: mvildosolae found that this ends the blue screens,
//! and two more people said so. It costs battery.
//!
//! What the two values mean: Microsoft's "Audio Device Class Inactivity Timer Implementation".

use crate::setting::Setting;
pub use crate::setting::{Card, State, names, state};
use crate::t;
use crate::win::*;

/// Seconds without a sound until the sound part sleeps, on battery and on mains; 0 is never.
pub const NAMES: [&str; 2] = ["ConservationIdleTime", "PerformanceIdleTime"];

const DISPLAY: &str = "{4d36e968-e325-11ce-bfc1-08002be10318}";
const SOUND: &str = r"hdaudio\func_01&ven_10de";

const SETTING: Setting = Setting {
    class: "{4d36e96c-e325-11ce-bfc1-08002be10318}",
    below: "PowerSettings",
    names: &NAMES,
    on: || seconds(0),
    plain: || Some(seconds(4)),
    saved: r"SOFTWARE\Scorpions Rebar\NVIDIA sound",
    made_for: |id| id.to_lowercase().starts_with(SOUND).then(|| SOUND.into()),
    no_driver: || t!("Windows has no driver key for this card."),
};

/// As the sound driver has them: four bytes, not a number.
pub fn seconds(n: u32) -> Value {
    Value { kind: 3, data: n.to_le_bytes().into() }
}

/// The cards of NVIDIA's that the program on the stick knows, from RTX 20 and GTX 16 on: a test
/// compares it with the list there.
pub fn needs(id: &str) -> bool {
    let id = id.to_uppercase();
    let device = id.strip_prefix("PCI\\VEN_10DE&DEV_").and_then(|r| u16::from_str_radix(r.get(..4)?, 16).ok());
    device.is_some_and(|d| d >= 0x1e00)
}

/// The sound parts of such a card, if this is a laptop and NVIDIA's sound driver is there; they go by the
/// card's name. It only reads.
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

/// The question before that.
pub fn question(names: &str, on: bool) -> String {
    if on {
        t!(
            "Keep the graphics card awake?\n\n{0}\n\nWindows switches this card off when nothing uses it. The big window can get lost then, and Windows crashes with a blue screen. This sets two values of NVIDIA's sound driver in Windows' registry, so that the card stays on. What was there is noted, and \"Let it sleep\" here puts it back.\n\nThe battery will not last as long: one user saw the card take up to 15 watts. Users of a similar tool say that it helps; we have not tried it on a real laptop yet. It counts from the next restart.",
            names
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
        t!("The card stays awake from the next restart on.\n\nIf that does not help: start Windows without the stick, open this program again and click \"Let it sleep\".")
    } else {
        t!("The card can sleep again from the next restart on.")
    }
}

/// A made-up laptop's card in a registry of its own.
#[cfg(any(test, debug_assertions))]
pub fn made_up(root: isize, number: &str, name: &str, matching: &str) -> Card {
    let id = format!("HDAUDIO\\FUNC_01&VEN_10DE&DEV_0092&SUBSYS_1A582002&REV_1001\\5&2283F625&0&{number}");
    SETTING.made_up(root, number, &id, name, matching)
}
