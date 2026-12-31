//! YetAnotherConfigLib 3.9.12 (isXander, LGPL-3.0) for Horizon: the option builders and the
//! config screen other mods draw their settings with, translated from its Minecraft 26.3 source.
//!
//! A mod builds a [`api::YetAnotherConfigLib`], keeps a [`gui::YaclScreen`] while its mod screen
//! is open, and hands it the screen hooks.

pub mod api;
pub mod controllers;
pub mod gfx;
pub mod gui;
