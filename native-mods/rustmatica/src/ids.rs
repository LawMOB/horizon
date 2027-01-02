//! Идентификаторы мода.

use mod_api::Identifier;

/// Пространство имён мода.
pub const NS: &str = "rustematica";

/// Идентификатор мода для horizon-mod.toml.
pub const MOD_ID: &str = "rustematica";

/// Базовый идентификатор.
pub fn base(id: &str) -> Identifier {
    let s = format!("{NS}:{id}");
    Identifier::parse(&s).expect("valid identifier")
}

/// Ключ перевода.
pub fn tk(key: &str) -> String {
    format!("rustematica.{key}")
}
