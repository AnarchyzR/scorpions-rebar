//! Scorpion's Rebar Setup: puts the program on a USB stick or an empty partition, so that nobody
//! has to format, unpack or type anything. The window is in `main.rs`; this is all that is behind it.
//!
//! Scorpion's Rebar by Wallsy: https://github.com/Wallsy19/scorpions-rebar
//! Copyright (C) 2026 Wallsy. GNU General Public License, version 3 (LICENSE.md), with additional
//! terms under its section 7 (CREDIT.md): the line above stays in every copy and changed version.

pub mod amd;
pub mod awake;
pub mod boot;
pub mod disks;
pub mod lang;
pub mod package;
pub mod pc;
pub mod rest;
pub mod setting;
pub mod sleep;
pub mod steps;
pub mod targets;
pub mod update;
pub mod win;
pub mod work;

#[cfg(test)]
mod tests;
