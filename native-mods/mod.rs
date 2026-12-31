//! Source-only mods linked into the host by its horizon-extras feature.
//! Keep this registry and sources.toml in sync when adding another source mod.

#[path = "spectra/src/lib.rs"]
mod spectra;
#[path = "waypoints/src/lib.rs"]
mod waypoints;
#[path = "stretched-resolution/src/lib.rs"]
mod stretched_resolution;
#[cfg(target_os = "ios")]
#[path = "lyrics-mod/src/lib.rs"]
mod lyrics;

use mod_api::__private::game::Fields;
use mod_api::__private::native::BuiltMod;
use mod_api::{ModEntry, Side};

const WAYPOINTS: BuiltMod = BuiltMod {
    id: "horizon_waypoints",
    version: "0.1.3",
    side: Side::Client,
};
const STRETCHED: BuiltMod = BuiltMod {
    id: "horizon_stretched_resolution",
    version: "0.1.0",
    side: Side::Client,
};
#[cfg(target_os = "ios")]
const LYRICS: BuiltMod = BuiltMod {
    id: "overtone_lyrics",
    version: "1.1.0",
    side: Side::Client,
};
const BLAZEMATICA: BuiltMod = BuiltMod {
    id: blazematica::ID,
    version: blazematica::VERSION,
    side: Side::Client,
};
const SPECTRA: BuiltMod = BuiltMod {
    id: "horizon_spectra",
    version: "0.1.0",
    side: Side::Client,
};
const VILLAGER: BuiltMod = BuiltMod {
    id: mod_villager::MOD_ID,
    version: mod_villager::VERSION,
    side: Side::Client,
};
const SOURCES: &[BuiltMod] = &[
    WAYPOINTS,
    STRETCHED,
    #[cfg(target_os = "ios")]
    LYRICS,
    BLAZEMATICA,
    SPECTRA,
    VILLAGER,
];

type Inventory = (Vec<ModEntry>, &'static [BuiltMod]);

pub(crate) fn with_builtins(
    mut entries: Vec<ModEntry>,
    built: &'static [BuiltMod],
) -> Result<Inventory, String> {
    // Validate every identity before changing the registry or renderer.
    for source in SOURCES {
        if entries.iter().any(|entry| entry.fields().id == source.id)
            || built.iter().any(|entry| entry.id == source.id)
        {
            return Err(format!(
                "{} is already linked; remove the duplicate native mod",
                source.id
            ));
        }
    }
    // The aspect provider also respects the ordinary Mods enable switch.
    horizon_client::viewport::install_aspect_provider(stretched_resolution::requested_aspect);
    entries.push(ModEntry::new(WAYPOINTS.id, waypoints::hooks()));
    entries.push(ModEntry::new(STRETCHED.id, stretched_resolution::hooks()));
    #[cfg(target_os = "ios")]
    entries.push(ModEntry::new(LYRICS.id, lyrics::hooks()));
    entries.push(ModEntry::new(BLAZEMATICA.id, blazematica::hooks()));
    entries.push(ModEntry::new(SPECTRA.id, spectra::hooks()));
    entries.push(ModEntry::new(VILLAGER.id, mod_villager::hooks()));
    let mut inventory = built.to_vec();
    inventory.extend_from_slice(SOURCES);
    Ok((entries, Box::leak(inventory.into_boxed_slice())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_inventory_and_hooks_have_the_same_identity() {
        let (entries, built) = with_builtins(Vec::new(), &[]).unwrap();
        assert_eq!(entries.len(), SOURCES.len());
        assert_eq!(built.len(), SOURCES.len());
        for (entry, source) in entries.iter().zip(SOURCES) {
            assert_eq!(entry.fields().id, source.id);
            assert!(built.iter().any(|package| package.id == source.id
                && package.version == source.version && package.side == Side::Client));
        }
    }

    #[test]
    fn duplicate_source_code_or_inventory_refuses_registration() {
        let (entries, _) = with_builtins(Vec::new(), &[]).unwrap();
        assert!(with_builtins(entries, &[]).is_err());
        for source in SOURCES {
            let built = Box::leak(vec![*source].into_boxed_slice());
            assert!(with_builtins(Vec::new(), built).is_err());
        }
    }
}
