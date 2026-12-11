//! Source-only mods linked into the host by its horizon-extras feature.
//! Keep this registry and sources.toml in sync when adding another source mod.

#[path = "waypoints/src/lib.rs"]
mod waypoints;

use mod_api::__private::game::Fields;
use mod_api::__private::native::BuiltMod;
use mod_api::{ModEntry, Side};

const WAYPOINTS: BuiltMod = BuiltMod {
    id: "horizon_waypoints",
    version: "0.1.3",
    side: Side::Client,
};

type Inventory = (Vec<ModEntry>, &'static [BuiltMod]);

pub(crate) fn with_builtins(
    mut entries: Vec<ModEntry>,
    built: &'static [BuiltMod],
) -> Result<Inventory, String> {
    // A library or legacy bundle must not install a second instance of this mod.
    if entries.iter().any(|entry| entry.fields().id == WAYPOINTS.id)
        || built.iter().any(|entry| entry.id == WAYPOINTS.id)
    {
        return Err(format!(
            "{} is already linked; remove the duplicate native mod",
            WAYPOINTS.id
        ));
    }
    entries.push(ModEntry::new(WAYPOINTS.id, waypoints::hooks()));
    let mut inventory = built.to_vec();
    inventory.push(WAYPOINTS);
    Ok((entries, Box::leak(inventory.into_boxed_slice())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_inventory_and_hooks_have_the_same_identity() {
        let (entries, built) = with_builtins(Vec::new(), &[]).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].fields().id, "horizon_waypoints");
        assert_eq!(built.len(), 1);
        assert_eq!(built[0].id, entries[0].fields().id);
        assert_eq!(built[0].version, "0.1.3");
        assert_eq!(built[0].side, Side::Client);
    }

    #[test]
    fn duplicate_source_code_or_inventory_refuses_registration() {
        let (entries, _) = with_builtins(Vec::new(), &[]).unwrap();
        assert!(with_builtins(entries, &[]).is_err());
        assert!(with_builtins(Vec::new(), &[WAYPOINTS]).is_err());
    }
}
