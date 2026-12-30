//! Cairn Browser library exports — pure-Rust browser modules integrated with
//! the independent Cairn web rendering engine (`cairn-engine`).

#![forbid(unsafe_code)]

pub mod adblock;
pub mod bookmarks;
pub mod chrome;
pub mod downloads;
pub mod engines;
pub mod games;
#[cfg(feature = "desktop-gui")]
pub mod gui;
pub mod motion;
pub mod shield;
pub mod state;
