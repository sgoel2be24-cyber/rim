//! Everything about Rim that is not macOS: reading fingers, and deciding what they mean.
//! The Mac app and the browser demo both run this exact code.
pub mod config;
pub mod controller;
pub mod ddc;
pub mod engine;
pub mod spring;
pub mod taps;

pub use config::{Config, Control, Corner, Edge};
pub use controller::{Controller, Platform};
pub use engine::{Contact, Engine, Event, Mods, Sides};
pub use spring::Spring;
pub use taps::Taps;
