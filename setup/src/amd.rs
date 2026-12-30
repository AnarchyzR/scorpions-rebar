//! AMD's Windows driver leaves the big window unused on RX 400, RX 500, RX Vega and Radeon VII until
//! three values are set for the card in Windows' registry (ReBarUEFI's users found them). This says which
//! cards and which values; `setting.rs` sets them, remembers what was there, and puts that back.

use crate::setting::Setting;
pub use crate::setting::{Card, State, names, state, waits_for_restart};
use crate::t;
use crate::win::*;

/// Each of them is the number 1 when the setting is on.
pub const NAMES: [&str; 3] = ["KMD_RebarControlMode", "KMD_RebarControlSupport", "KMD_EnableReBarForLegacyASIC"];

/// The values lie in the display driver's own key. AMD's driver comes without them.
const SETTING: Setting = Setting {
    class: "{4d36e968-e325-11ce-bfc1-08002be10318}",
    below: "",
    names: &NAMES,
    on: |_| Value::number(1),
    plain: |_| vec![None; NAMES.len()],
    saved: r"SOFTWARE\Scorpions Rebar\AMD",
    made_for: |id| device_of(id).map(|d| format!("pci\\ven_1002&dev_{d:04x}")),
    windows: None,
    no_driver: || t!("AMD's driver is not installed for this card."),
};

/// The cards that need it, by their device number: the ones the program on the stick knows as Polaris
/// and Vega. A test compares the two lists.
pub fn needs(device: u16) -> bool {
    matches!(device, 0x67c0..=0x67ff | 0x6fdf | 0x6980..=0x699f | 0x6860..=0x687f | 0x66a0..=0x66af)
}

/// The device number in `PCI\VEN_1002&DEV_67DF&...`, if it is a card of AMD's.
pub fn device_of(id: &str) -> Option<u16> {
    let rest = id.to_uppercase();
    u16::from_str_radix(rest.strip_prefix("PCI\\VEN_1002&DEV_")?.get(..4)?, 16).ok()
}

/// The cards in this PC that need the setting. It only reads.
pub fn cards() -> Vec<Card> {
    let found = SETTING.present(|id| device_of(id).is_some_and(needs));
    found.iter().map(|(name, id, key)| card(LOCAL_MACHINE, name, id, key)).collect()
}

/// A card as Windows tells of it: its name, its place, its driver's key.
pub fn card(root: isize, name: &str, id: &str, key: &str) -> Card {
    let mut c = SETTING.card(root, name, id, key);
    if c.state == State::NoDriver || c.name.is_empty() {
        c.name = t!("AMD card (RX 400, RX 500, RX Vega or Radeon VII)").into();
    }
    c
}

/// Turns the setting on for this card, from the next restart on.
pub fn turn_on(root: isize, card: &Card) -> Result<(), String> {
    SETTING.turn_on(root, card)
}

/// Puts back what was there before.
pub fn turn_off(root: isize, card: &Card) -> Result<(), String> {
    SETTING.turn_off(root, card)
}

/// Turns it on or off for all of them, and says what went wrong with which.
pub fn switch(root: isize, cards: &[Card], on: bool) -> Result<(), String> {
    SETTING.switch(root, cards, on)
}

/// The question before the setting is changed, in the setup and in the games' window.
pub fn question(names: &str, on: bool) -> String {
    if on {
        t!(
            "Turn on AMD's setting for the big window?\n\n{0}\n\nAMD's Windows driver does not use the big window on this card by itself. This sets three values for this card in Windows' registry, so that it does. What was there is noted, and \"Turn it off\" here puts it back.\n\nAMD does not support this on this card, and we have not tried it on a real one yet. It counts from the next restart.",
            names
        )
    } else {
        t!(
            "Turn off AMD's setting for the big window?\n\n{0}\n\nThe three values in Windows' registry go back to what they were before. It counts from the next restart.",
            names
        )
    }
}

/// When it is done.
pub fn done(on: bool) -> &'static str {
    if on {
        t!(
            "AMD's setting is on. It counts from the next restart.\n\nIf Windows has trouble after that: start it without the stick, open this program again and click \"Turn it off\"."
        )
    } else {
        t!("AMD's setting is off again. It counts from the next restart.")
    }
}

/// A made-up AMD card in a registry of its own, as Windows has them.
#[cfg(any(test, debug_assertions))]
pub fn made_up(root: isize, number: &str, device: u16, name: &str, matching: &str) -> Card {
    let id = format!("PCI\\VEN_1002&DEV_{device:04X}&SUBSYS_E3661DA2&REV_E7\\4&2283F625&0&00{number}");
    let c = SETTING.made_up(root, number, &id, name, matching, "31.0.21921.1000");
    card(root, name, &id, &c.key)
}
