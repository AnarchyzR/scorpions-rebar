//! Scorpion's Rebar Games: Windows shows here whether the card's big window is open, which games
//! NVIDIA's or AMD's driver lets use it, and what that does to their frame rate. The window itself is in
//! `main.rs`; this is all that is behind it.
//!
//! Scorpion's Rebar by Wallsy: https://github.com/Wallsy19/scorpions-rebar
//! Copyright (C) 2026 Wallsy. GNU General Public License, version 3 (LICENSE.md), with additional
//! terms under its section 7 (CREDIT.md): the line above stays in every copy and changed version.

pub mod card;
pub mod driver;
pub mod find;
pub mod fps;
pub mod guide;
pub mod last;
pub mod overlay;
pub mod radeon;
pub mod report;
pub mod store;
pub mod switch;
pub mod sys;
/// AMD's setting for the older cards, as the setup turns it.
#[path = "../../setup/src/amd.rs"]
pub mod amd;
#[path = "../../setup/src/setting.rs"]
pub mod setting;
/// What Windows says of the card's slot, for sleep.
#[path = "../../setup/src/sleep.rs"]
pub mod sleep;
/// The languages, as in the setup.
#[path = "../../setup/src/lang.rs"]
pub mod lang;
/// Newer versions, as in the setup.
#[path = "../../setup/src/update.rs"]
pub mod update;
/// The parts of Windows that the setup calls too.
#[path = "../../setup/src/win.rs"]
pub mod win;

#[cfg(test)]
mod tests;
