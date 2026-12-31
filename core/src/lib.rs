#![forbid(unsafe_code)]
pub mod agent;
pub mod desktop;
pub mod effects;
pub mod hooks;
pub mod notification;
mod shortcut;
pub mod storage;
pub mod tones;

pub use shortcut::Shortcut;
