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

/// RX Vega and Radeon VII. Their driver is the same Polaris/Vega branch.
pub fn vega(device: u16) -> bool {
    matches!(device, 0x6860..=0x687f | 0x66a0..=0x66af)
}

/// Official Polaris/Vega drivers after 25.3.1 (`31.0.21921.1000`) stop the card when these three
/// values are set. Issue 42: Vega 56, driver 26.12.1 (`31.0.21927.6001`), Code 43 and a black screen.
/// Other numbering, such as a modified driver, is left alone.
pub fn too_new_for_vega(version: &str) -> bool {
    let mut parts = version.split('.').map(|p| p.parse::<u32>().ok());
    matches!(
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(Some(31)), Some(Some(0)), Some(Some(build)), Some(Some(_)), None) if (21922..22000).contains(&build)
    )
}

/// The driver's version of this card, as Windows notes it. Empty if it cannot be read.
fn driver_version(root: isize, card: &Card) -> String {
    let path = format!(r"SYSTEM\CurrentControlSet\Control\Class\{}", card.key);
    Key::open(root, &path, false).ok().and_then(|k| k.get("DriverVersion").ok().flatten()).map(|v| v.text()).unwrap_or_default()
}

/// Why this card's setting must stay off, if it must.
pub fn held_back(root: isize, card: &Card) -> Option<String> {
    let device = device_of(&card.id)?;
    let version = driver_version(root, card);
    (vega(device) && too_new_for_vega(&version)).then(|| {
        t!(
            "This AMD driver ({0}) is newer than 25.3.1. On an RX Vega or a Radeon VII, turning this setting on can stop the card: one PC with driver 26.12.1 got a black screen and Code 43. Nothing was changed. The stick can still open the big window, but the driver may not use it. 25.3.1 is the last driver where this setting is known to work.",
            version
        )
    })
}

/// Turns the setting on for this card, from the next restart on.
pub fn turn_on(root: isize, card: &Card) -> Result<(), String> {
    if let Some(why) = held_back(root, card) {
        return Err(why);
    }
    SETTING.turn_on(root, card)
}

/// Puts back what was there before.
pub fn turn_off(root: isize, card: &Card) -> Result<(), String> {
    SETTING.turn_off(root, card)
}

/// Turns it on or off for all of them, and says what went wrong with which.
pub fn switch(root: isize, cards: &[Card], on: bool) -> Result<(), String> {
    if !on {
        return SETTING.switch(root, cards, on);
    }
    let mut held = Vec::new();
    let mut rest = Vec::new();
    for card in cards {
        if card.state == State::Off && let Some(why) = held_back(root, card) {
            held.push(format!("{}: {why}", card.name));
        } else {
            rest.push(card.clone());
        }
    }
    let switched = if rest.is_empty() { Ok(()) } else { SETTING.switch(root, &rest, true) };
    match (switched, held.is_empty()) {
        (Ok(()), true) => Ok(()),
        (Ok(()), false) => Err(held.join("\n\n")),
        (Err(e), true) => Err(e),
        (Err(e), false) => Err(format!("{e}\n\n{}", held.join("\n\n"))),
    }
}

/// The three values as they are now, with the number of the driver's key and the driver's version:
/// `0001: 0, 1, 1, driver 31.0.21921.1000`. For a report: a modified driver puts them back at every start, as
/// its users found, and AMD's own does not.
pub fn values(root: isize, card: &Card) -> String {
    let path = format!(r"SYSTEM\CurrentControlSet\Control\Class\{}", card.key);
    let key = Key::open(root, &path, false).ok();
    let one = |n: &str| {
        let v = key.as_ref().and_then(|k| k.get(n).ok().flatten());
        v.map_or("-".into(), |v| <[u8; 4]>::try_from(v.data.as_slice()).map_or("?".into(), |b| u32::from_le_bytes(b).to_string()))
    };
    format!("{}: {}, driver {}", card.key.rsplit('\\').next().unwrap_or_default(), NAMES.map(one).join(", "), driver_version(root, card))
}

/// How it is after the card's driver was restarted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// The setting stayed, and the big window too.
    Stayed,
    /// AMD's driver put the setting back by itself.
    Undone,
    /// The driver did not start again, or the big window is gone.
    Trouble,
}

/// What came of it: `window` is the card's window now, in MB.
pub fn after(started: bool, state: Option<State>, window: u64) -> After {
    match state {
        _ if !started || window <= 256 => After::Trouble,
        Some(State::On) => After::Stayed,
        Some(State::Off) => After::Undone,
        _ => After::Trouble,
    }
}

/// The question before the card's driver is restarted.
pub fn restart_question() -> &'static str {
    t!(
        "AMD's setting is on. It counts from the next restart of AMD's driver.\n\nRestart only the driver now, and not the PC? On some PCs AMD's driver turns the setting off again when the whole PC restarts.\n\nClose your games first. The screen goes black for some seconds. If it stays black for more than a minute, hold the power button until the PC is off, then start it again."
    )
}

pub fn restarted(after: After, values: &str) -> String {
    match after {
        After::Stayed => t!("AMD's driver has started again, and the setting stayed on. Try a game now.\n\nIf Windows has trouble: start it without the stick, open this program again and click \"Turn it off\".").into(),
        After::Undone => t!("AMD's driver has started again, but it turned the setting off by itself. Please tell us, with this line: {0}", values),
        After::Trouble => t!("AMD's driver did not start again as it should. Please restart the PC, and tell us, with this line: {0}", values),
    }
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
