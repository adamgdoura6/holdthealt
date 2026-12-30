//! Everything in HoldTheAlt that talks to Windows. Empty on other systems, so the workspace still builds there.
#![cfg(windows)]
pub mod download;
pub mod input;
pub mod microphone;
pub mod system;
pub mod ui;

pub use windows::core::Error;
