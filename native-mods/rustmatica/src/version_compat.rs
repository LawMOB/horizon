//! Schematic normalization for schematics made by Minecraft 1.20 and newer.
//!
//! Older `.litematic` and `.schem` files can contain renamed blocks or
//! properties that changed between versions. The host-facing pass reads the
//! player's own block metadata and default block states at runtime, so no
//! copied vanilla table is shipped with the mod.

use std::collections::BTreeMap;

use mod_api::ClientHost;

use crate::schematic::litematic::Schematic;
use crate::schematic::palette::PaletteEntry;

/// Earliest Minecraft version whose schematics are supported.
pub const MIN_SUPPORTED_MINECRAFT: &str = "1.20";

/// Rename block ids that changed after 1.20.
pub fn canonical_block_id(block_id: &str) -> String {
    let with_ns = if block_id.contains(':') {
        block_id.to_string()
    } else {
        format!("minecraft:{block_id}")
    };
    match with_ns.as_str() {
        // 1.20.3: grass -> short_grass
        "minecraft:grass" => "minecraft:short_grass".to_string(),
        // 1.21.9: chain -> iron_chain
        "minecraft:chain" => "minecraft:iron_chain".to_string(),
        // Older aliases still found in 1.20-era files:
        "minecraft:grass_path" => "minecraft:dirt_path".to_string(),
        "minecraft:sign" => "minecraft:oak_sign".to_string(),
        "minecraft:wall_sign" => "minecraft:oak_wall_sign".to_string(),
        _ => with_ns,
    }
}

fn normalise_creaking_heart(props: &mut BTreeMap<String, String>) {
    // 1.21.3: creaking=disabled|dormant|active
    // 1.21.4: active=true|false
    // 1.21.5+: creaking_heart_state=uprooted|dormant|awake
    if let Some(value) = props.remove("creaking") {
        let mapped = match value.as_str() {
            "active" => "awake",
            "disabled" | "dormant" => "dormant",
            other => other,
        };
        props
            .entry("creaking_heart_state".to_string())
            .or_insert_with(|| mapped.to_string());
    }
    if let Some(value) = props.remove("active") {
        let mapped = match value.as_str() {
            "true" => "awake",
            "false" => "dormant",
            other => other,
        };
        props
            .entry("creaking_heart_state".to_string())
            .or_insert_with(|| mapped.to_string());
    }
    if let Some(value) = props.get("creaking_heart_state").cloned() {
        let mapped = match value.as_str() {
            "active" | "awake" => "awake",
            "disabled" | "dormant" => "dormant",
            "uprooted" => "uprooted",
            _ => "dormant",
        };
        props.insert("creaking_heart_state".to_string(), mapped.to_string());
    }
}

/// Host-independent normalization: aliases and property-history rewrites that
/// do not depend on the running game's registry.
pub fn normalize_entry(entry: &mut PaletteEntry) {
    if entry.is_air() {
        if !entry.block_id.contains(':') {
            entry.block_id = format!("minecraft:{}", entry.block_id);
        }
        return;
    }
    let block_id = canonical_block_id(&entry.block_id);
    let mut props: BTreeMap<String, String> = entry.properties.iter().cloned().collect();

    if block_id == "minecraft:creaking_heart" {
        normalise_creaking_heart(&mut props);
    }

    entry.block_id = block_id;
    entry.properties = props.into_iter().collect();
    entry.canonicalize();
}

fn format_state(block_id: &str, props: &[(String, String)]) -> String {
    if props.is_empty() {
        return block_id.to_string();
    }
    let mut props: Vec<(&str, &str)> = props
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    props.sort_by(|a, b| a.0.cmp(b.0));
    let body = props
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(",");
    format!("{block_id}[{body}]")
}

/// Normalize an entry against a runtime state parser/resolver.
///
/// `parse_state` takes a namespaced block state string and returns the
/// canonical state string for the running game, or `None` when the block or
/// properties are unknown. The default state is obtained by asking for the
/// bare block id (for example `minecraft:barrier`), which fills properties
/// added in newer versions and canonicalizes their values. Each property from
/// the schematic is then applied in turn; properties the current game no
/// longer knows are dropped instead of making the whole state invalid.
pub fn normalize_entry_with<F>(entry: &mut PaletteEntry, parse_state: &F)
where
    F: Fn(&str) -> Option<String>,
{
    normalize_entry(entry);
    if entry.is_air() {
        return;
    }
    let Some(default_state) = parse_state(&entry.block_id) else {
        return;
    };
    let Some(default_entry) = PaletteEntry::parse_state_string(&default_state) else {
        return;
    };

    let mut props: BTreeMap<String, String> =
        default_entry.properties.iter().cloned().collect();
    for (key, value) in std::mem::take(&mut entry.properties) {
        props.insert(key.clone(), value);
        let ordered: Vec<(String, String)> =
            props.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let candidate = format_state(&entry.block_id, &ordered);
        if let Some(canonical) = parse_state(&candidate) {
            if let Some(canonical_entry) = PaletteEntry::parse_state_string(&canonical) {
                props = canonical_entry.properties.into_iter().collect();
            }
        } else {
            // Property or value is not accepted by this game version: drop it
            // and keep the default/previous accepted state.
            let default_props: BTreeMap<String, String> = default_entry
                .properties
                .iter()
                .cloned()
                .collect();
            match default_props.get(&key) {
                Some(default_value) => {
                    props.insert(key, default_value.clone());
                }
                None => {
                    props.remove(&key);
                }
            }
        }
    }

    entry.properties = props.into_iter().collect();
    entry.canonicalize();
}

/// Normalize an entry using the running game's block metadata.
pub fn normalize_entry_with_host(entry: &mut PaletteEntry, host: &dyn ClientHost) {
    normalize_entry_with(entry, &|state| {
        host.block_state_id(state)
            .and_then(|parsed| host.block_state_string(parsed))
    });
}

/// Host-independent normalization of a whole schematic (used during file
/// parsing and in unit tests without a running client).
pub fn normalize_schematic(schematic: &mut Schematic) {
    for region in &mut schematic.regions {
        for entry in region.palette.entries_mut() {
            normalize_entry(entry);
        }
    }
    schematic.revision = schematic.revision.wrapping_add(1);
}

/// Normalize a whole schematic against the running game's block metadata.
pub fn normalize_schematic_with_host(schematic: &mut Schematic, host: &dyn ClientHost) {
    for region in &mut schematic.regions {
        for entry in region.palette.entries_mut() {
            normalize_entry_with_host(entry, host);
        }
    }
    schematic.revision = schematic.revision.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(state: &str) -> PaletteEntry {
        PaletteEntry::parse_state_string(state).unwrap()
    }

    #[test]
    fn renames_blocks_after_1_20() {
        let mut e = entry("minecraft:grass");
        normalize_entry(&mut e);
        assert_eq!(e.block_id, "minecraft:short_grass");

        let mut e = entry("minecraft:chain[axis=x,waterlogged=false]");
        normalize_entry(&mut e);
        assert_eq!(e.block_id, "minecraft:iron_chain");
        assert_eq!(
            e.properties,
            vec![
                ("axis".to_string(), "x".to_string()),
                ("waterlogged".to_string(), "false".to_string())
            ]
        );
    }

    /// Tiny test fixture that behaves like the game's parser for the blocks
    /// exercised here: it fills omitted defaults, rejects unknown values and
    /// returns canonical, property-sorted state strings.
    fn fake_game(state: &str) -> Option<String> {
        let e = PaletteEntry::parse_state_string(state)?;
        let defaults: &[(&str, &str)] = match e.block_id.as_str() {
            "minecraft:air" => &[],
            "minecraft:barrier" => &[("waterlogged", "false")],
            "minecraft:player_head" => &[("powered", "false"), ("rotation", "0")],
            "minecraft:trial_spawner" => &[
                ("ominous", "false"),
                ("trial_spawner_state", "inactive"),
            ],
            "minecraft:stone" => &[],
            _ => return None,
        };
        let mut props: BTreeMap<String, String> = defaults
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        for (key, value) in &e.properties {
            let allowed = match (e.block_id.as_str(), key.as_str(), value.as_str()) {
                ("minecraft:barrier", "waterlogged", "true" | "false") => {
                    Some(("waterlogged", value.as_str()))
                }
                ("minecraft:player_head", "powered", "true" | "false") => {
                    Some(("powered", value.as_str()))
                }
                ("minecraft:player_head", "rotation", "0" | "1" | "2" | "3") => {
                    Some(("rotation", value.as_str()))
                }
                ("minecraft:trial_spawner", "ominous", "true" | "false") => {
                    Some(("ominous", value.as_str()))
                }
                (
                    "minecraft:trial_spawner",
                    "trial_spawner_state",
                    "inactive" | "active" | "waiting_for_players" | "ejecting_reward",
                ) => Some(("trial_spawner_state", value.as_str())),
                ("minecraft:stone", _, _) => None,
                _ => return None,
            };
            if let Some((k, v)) = allowed {
                props.insert(k.to_string(), v.to_string());
            } else {
                return None;
            }
        }
        let ordered: Vec<(String, String)> = props.into_iter().collect();
        Some(format_state(&e.block_id, &ordered))
    }

    #[test]
    fn fills_properties_added_in_newer_versions() {
        let mut barrier = entry("minecraft:barrier");
        normalize_entry_with(&mut barrier, &fake_game);
        assert!(barrier
            .properties
            .contains(&("waterlogged".to_string(), "false".to_string())));

        let mut head = entry("minecraft:player_head[rotation=3]");
        normalize_entry_with(&mut head, &fake_game);
        assert!(head
            .properties
            .contains(&("powered".to_string(), "false".to_string())));
        assert!(head
            .properties
            .contains(&("rotation".to_string(), "3".to_string())));

        let mut spawner = entry("minecraft:trial_spawner[trial_spawner_state=active]");
        normalize_entry_with(&mut spawner, &fake_game);
        assert!(spawner
            .properties
            .contains(&("ominous".to_string(), "false".to_string())));
        assert!(spawner
            .properties
            .contains(&("trial_spawner_state".to_string(), "active".to_string())));
    }

    #[test]
    fn maps_creaking_heart_property_history() {
        let mut old_enum = entry("minecraft:creaking_heart[axis=x,creaking=active]");
        normalize_entry(&mut old_enum);
        assert_eq!(
            old_enum
                .properties
                .iter()
                .find(|(k, _)| k == "creaking_heart_state")
                .map(|(_, v)| v.as_str()),
            Some("awake")
        );
        assert!(!old_enum.properties.iter().any(|(k, _)| k == "creaking"));

        let mut old_bool = entry("minecraft:creaking_heart[active=true,axis=y,natural=true]");
        normalize_entry(&mut old_bool);
        assert_eq!(
            old_bool
                .properties
                .iter()
                .find(|(k, _)| k == "creaking_heart_state")
                .map(|(_, v)| v.as_str()),
            Some("awake")
        );
        assert!(!old_bool.properties.iter().any(|(k, _)| k == "active"));

        let mut dormant = entry("minecraft:creaking_heart[active=false,axis=z]");
        normalize_entry(&mut dormant);
        assert_eq!(
            dormant
                .properties
                .iter()
                .find(|(k, _)| k == "creaking_heart_state")
                .map(|(_, v)| v.as_str()),
            Some("dormant")
        );
    }

    #[test]
    fn unknown_block_keeps_its_properties() {
        let mut e = entry("mymod:custom_block[foo=bar]");
        normalize_entry(&mut e);
        assert_eq!(e.block_id, "mymod:custom_block");
        assert_eq!(e.properties, vec![("foo".to_string(), "bar".to_string())]);
    }

    #[test]
    fn loading_old_litematic_normalizes_palette() {
        use crate::schematic::litematic::{load_schematic, Schematic};
        use crate::schematic::palette::Palette;
        use crate::schematic::region::RegionInfo;
        use crate::schematic::transform::LocalBlockPos;

        let mut palette = Palette::new();
        palette.add(PaletteEntry::new("minecraft:air".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:grass".into(), vec![]));
        palette.add(PaletteEntry::new("minecraft:barrier".into(), vec![]));
        palette.add(PaletteEntry::new(
            "minecraft:creaking_heart".into(),
            vec![("axis".into(), "x".into()), ("creaking".into(), "active".into())],
        ));
        palette.add(PaletteEntry::new(
            "minecraft:player_head".into(),
            vec![("rotation".into(), "0".into())],
        ));
        let region = RegionInfo::from_ids(
            "Old".into(),
            LocalBlockPos::new(0, 0, 0),
            LocalBlockPos::new(4, 1, 1),
            palette,
            &[1, 2, 3, 4],
        )
        .unwrap();
        let mut schematic = Schematic::from_regions("OldVersion", vec![region]);
        // The loader performs host-independent aliasing; the host-facing pass
        // fills defaults from the running game's block metadata.
        normalize_schematic_with(&mut schematic, &fake_game);
        let entries: Vec<&PaletteEntry> = schematic.regions[0].palette.iter().collect();

        let grass = entries
            .iter()
            .find(|e| e.block_id == "minecraft:short_grass")
            .expect("grass renamed to short_grass");
        assert_eq!(grass.block_id, "minecraft:short_grass");

        let barrier = entries
            .iter()
            .find(|e| e.block_id == "minecraft:barrier")
            .unwrap();
        assert!(barrier
            .properties
            .contains(&("waterlogged".to_string(), "false".to_string())));

        let heart = entries
            .iter()
            .find(|e| e.block_id == "minecraft:creaking_heart")
            .unwrap();
        assert!(heart
            .properties
            .contains(&("creaking_heart_state".to_string(), "awake".to_string())));
        assert!(!heart.properties.iter().any(|(k, _)| k == "creaking"));

        let head = entries
            .iter()
            .find(|e| e.block_id == "minecraft:player_head")
            .unwrap();
        assert!(head
            .properties
            .contains(&("powered".to_string(), "false".to_string())));

        // Keep the round-trip path exercised as well.
        let bytes = schematic.to_litematic().unwrap();
        let loaded = load_schematic(&bytes).unwrap();
        let grass_loaded = loaded.regions[0]
            .palette
            .iter()
            .find(|e| e.block_id == "minecraft:short_grass")
            .unwrap();
        assert_eq!(grass_loaded.block_id, "minecraft:short_grass");
    }

    fn normalize_schematic_with<F: Fn(&str) -> Option<String>>(
        schematic: &mut Schematic,
        parse_state: &F,
    ) {
        for region in &mut schematic.regions {
            for entry in region.palette.entries_mut() {
                normalize_entry_with(entry, parse_state);
            }
        }
    }
}
