//! Слой `schematic_core` — чистое ядро формата схем.
//!
//! Не зависит от Horizon API. Работает с owned-типами.

pub mod capture;
pub mod litematic;
pub mod metadata;
pub mod nbt;
pub mod palette;
pub mod region;
pub mod sponge;
pub mod transform;
pub mod validation;

pub use capture::*;
pub use litematic::*;
pub use metadata::*;
pub use nbt::*;
pub use palette::*;
pub use region::*;
pub use transform::*;
pub use validation::*;
