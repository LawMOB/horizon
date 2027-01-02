//! Runtime blockstate parsing and model resolution.
//!
//! Blockstate JSON is read from the player's own client resources at runtime.
//! The only compile-time knowledge here is naming rules used to ask the host
//! to bake candidate standalone models; no vanilla model or blockstate table
//! is bundled with the mod.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use mod_api::{ClientHost, Identifier, ModelRef, PackType};

use crate::json::{parse_json, Json};
use crate::schematic::palette::PaletteEntry;

/// One part of a block state: a model id and its blockstate rotation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelPart {
    /// Model identifier (`minecraft:block/oak_stairs`).
    pub model: String,
    /// Rotation around X (0..4).
    pub x: u8,
    /// Rotation around Y (0..4).
    pub y: u8,
    /// Rotation around Z (0..4).
    pub z: u8,
}

impl ModelPart {
    fn new(model: String, x: u8, y: u8, z: u8) -> Self {
        Self { model, x, y, z }
    }
}

#[derive(Clone, Debug)]
enum Cond {
    And(Vec<Cond>),
    Or(Vec<Cond>),
    Props(Vec<(String, Vec<(String, bool)>)>),
}

#[derive(Clone, Debug)]
enum BlockstateDef {
    Variants(Vec<(Vec<(String, String)>, ModelPart)>),
    Multipart(Vec<(Option<Cond>, ModelPart)>),
}

/// A model part resolved to a baked handle and its precomputed transform.
#[derive(Clone, Debug)]
pub struct ResolvedPart {
    pub model: String,
    pub model_ref: ModelRef,
    pub transform: [f32; 12],
}

/// Fully resolved render state for one block state string.
#[derive(Clone, Debug)]
pub struct ResolvedRenderState {
    pub block_id: String,
    pub block_state: Option<mod_api::BlockState>,
    pub parts: Vec<ResolvedPart>,
}

/// Caches blockstate definitions, resolved parts, model handles and complete
/// per-state render records. Cleared on every resource reload or model bake.
#[derive(Default)]
pub struct BlockModelResolver {
    defs: HashMap<String, Option<BlockstateDef>>,
    state_parts: HashMap<String, Vec<ModelPart>>,
    models: BTreeMap<String, Option<ModelRef>>,
    render_states: HashMap<String, Option<ResolvedRenderState>>,
}

impl BlockModelResolver {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.defs.clear();
        self.state_parts.clear();
        self.models.clear();
        self.render_states.clear();
    }

    pub fn forget_model(&mut self, model_id: &str) {
        self.models.remove(model_id);
        self.render_states.clear();
    }

    /// Read the blockstate definition from the player's resources and resolve
    /// the parts selected by `raw_state_string`.
    pub fn resolve_parts(
        &mut self,
        host: &dyn ClientHost,
        raw_state_string: &str,
    ) -> Vec<ModelPart> {
        if let Some(parts) = self.state_parts.get(raw_state_string) {
            return parts.clone();
        }

        let Some(mut entry) = PaletteEntry::parse_state_string(raw_state_string) else {
            self.state_parts
                .insert(raw_state_string.to_string(), Vec::new());
            return Vec::new();
        };
        crate::version_compat::normalize_entry_with_host(&mut entry, host);
        let normalized = entry.state_string();
        let canonical = canonical_state_string(host, &normalized);
        let Some(entry) = PaletteEntry::parse_state_string(&canonical) else {
            self.state_parts
                .insert(raw_state_string.to_string(), Vec::new());
            return Vec::new();
        };
        let block_id = entry.block_id.clone();
        let props: BTreeMap<String, String> = entry.properties.iter().cloned().collect();

        if !self.defs.contains_key(&block_id) {
            let parsed = load_blockstate(host, &block_id);
            self.defs.insert(block_id.clone(), parsed);
        }
        let parts = match self.defs.get(&block_id).and_then(|d| d.as_ref()) {
            Some(def) => resolve_def(def, &props),
            None => fallback_parts(&block_id),
        };
        self.state_parts
            .insert(raw_state_string.to_string(), parts.clone());
        parts
    }

    /// Resolve a baked standalone model handle. Must be called during setup,
    /// a resource reload, or while rendering (never cached across a bake).
    pub fn resolve_model(&mut self, host: &dyn ClientHost, model_id: &str) -> Option<ModelRef> {
        if let Some(cached) = self.models.get(model_id) {
            return *cached;
        }
        let namespaced = if model_id.contains(':') {
            model_id.to_string()
        } else {
            format!("minecraft:{model_id}")
        };
        let result = Identifier::parse(&namespaced)
            .ok()
            .and_then(|id| host.render_assets().model(&id).ok());
        self.models.insert(model_id.to_string(), result);
        result
    }

    /// Resolve and cache the complete render record for a block state string:
    /// block id, host block-state handle, model handles and part transforms.
    /// Repeated frames reuse this record without cloning part lists or
    /// re-running model lookups, blockstate parsing or transform setup.
    pub fn resolve_render_state(
        &mut self,
        host: &dyn ClientHost,
        raw_state_string: &str,
    ) -> Option<&ResolvedRenderState> {
        if !self.render_states.contains_key(raw_state_string) {
            let block_id = raw_state_string
                .split('[')
                .next()
                .unwrap_or(raw_state_string)
                .to_string();
            let resolved = if block_id == "minecraft:air" {
                None
            } else {
                let parts = self.resolve_parts(host, raw_state_string);
                if parts.is_empty() {
                    None
                } else {
                    let mut resolved_parts = Vec::with_capacity(parts.len());
                    let mut all_ok = true;
                    for part in &parts {
                        if let Some(model_ref) = self.resolve_model(host, &part.model) {
                            resolved_parts.push(ResolvedPart {
                                model: part.model.clone(),
                                model_ref,
                                transform: model_transform(part),
                            });
                        } else {
                            all_ok = false;
                            break;
                        }
                    }
                    if all_ok {
                        Some(ResolvedRenderState {
                            block_id,
                            block_state: host.block_state_id(raw_state_string),
                            parts: resolved_parts,
                        })
                    } else {
                        None
                    }
                }
            };
            self.render_states.insert(raw_state_string.to_string(), resolved);
        }
        self.render_states
            .get(raw_state_string)
            .and_then(|cached| cached.as_ref())
    }
}

/// Generate candidate model identifiers for a registered block id using
/// naming conventions only. These are requested from the host's model bake
/// (`standalone_models`); the actual blockstate files, model geometry and
/// sprites still come from the player's resources at runtime.
pub fn candidate_models_for_block(block_id: &str) -> Vec<String> {
    let namespaced = if block_id.contains(':') {
        block_id.to_string()
    } else {
        format!("minecraft:{block_id}")
    };
    let Some((ns, path)) = namespaced.split_once(':') else {
        return Vec::new();
    };
    let mut out: BTreeSet<String> = BTreeSet::new();
    let mut add = |sub: &str| {
        out.insert(format!("{ns}:block/{sub}"));
    };

    // Waxed copper blocks and infested stone blocks reuse their unwaxed /
    // uninfested model files.
    let mut variants: Vec<String> = Vec::new();
    if let Some(unwaxed) = path.strip_prefix("waxed_") {
        variants.push(unwaxed.to_string());
    } else if let Some(plain) = path.strip_prefix("infested_") {
        variants.push(plain.to_string());
    } else {
        variants.push(path.to_string());
    }

    for p in &variants {
        let p = p.as_str();

        let special_base = p.ends_with("_banner")
            || p.ends_with("_bed")
            || p == "candle"
            || p.ends_with("_candle")
            || p.ends_with("_door")
            || p.ends_with("_trapdoor")
            || p.ends_with("_fence")
            || p.ends_with("_wall")
            || p.ends_with("_pane")
            || p.ends_with("_bars")
            || (p.ends_with("_head") || p.ends_with("_skull")) && p != "piston_head"
            || (p.ends_with("_sign")
                && !p.contains("_wall_sign")
                && !p.contains("_wall_hanging_sign"))
            || (p.ends_with("_hanging_sign") && !p.contains("_wall_hanging_sign"))
            || p == "snow"
            || matches!(
                p,
                "bamboo"
                    | "bee_nest"
                    | "beehive"
                    | "bell"
                    | "bubble_column"
                    | "cave_air"
                    | "void_air"
                    | "repeater"
                    | "powder_snow_cauldron"
                    | "water_cauldron"
                    | "nether_wart"
                    | "sweet_berry_bush"
                    | "small_dripleaf"
                    | "scaffolding"
                    | "suspicious_gravel"
                    | "suspicious_sand"
                    | "light"
                    | "tripwire"
                    | "sulfur_spike"
                    | "test_block"
            )
            || (p.ends_with("_log") && p.contains("cherry"))
            || p == "frosted_ice"
            || p == "leaf_litter"
            || p == "pink_petals"
            || p == "wildflowers"
            || p == "respawn_anchor"
            || p == "cocoa"
            || p == "shelf_mushroom"
            || p == "fire"
            || p == "soul_fire"
            || p == "redstone_wire"
            || p == "pointed_dripstone"
            || p == "nether_portal"
            || p == "pitcher_crop"
            || p.ends_with("_crops")
            || matches!(
                p,
                "beetroots"
                    | "carrots"
                    | "potatoes"
                    | "wheat"
                    | "melon_stem"
                    | "pumpkin_stem"
                    | "torchflower_crop"
            )
            || (p.starts_with("tall_") && p != "tall_dry_grass")
            || matches!(
                p,
                "large_fern" | "lilac" | "peony" | "rose_bush" | "sunflower" | "pitcher_plant"
            );
        if !special_base {
            add(p);
        }

        if p == "candle_cake" || p.ends_with("_candle_cake") {
            add(&format!("{p}_lit"));
        } else if p == "candle" || p.ends_with("_candle") {
            for count in ["one_candle", "two_candles", "three_candles", "four_candles"] {
                add(&format!("{p}_{count}"));
                add(&format!("{p}_{count}_lit"));
            }
        } else if p.ends_with("_banner") {
            add("banner");
        } else if p == "piston_head" {
            add(&format!("{p}_short"));
            add(&format!("{p}_sticky"));
            add(&format!("{p}_short_sticky"));
        } else if p.ends_with("_head") || p.ends_with("_skull") {
            add("skull");
        } else if p.ends_with("_bed") {
            add(&format!("{p}_foot"));
            add(&format!("{p}_head"));
        } else if p.ends_with("_slab") {
            // Double slabs use the full-block model, which is not derivable
            // from the slab id for every material; only register the slab's
            // own two models. A double slab with an unresolved full model
            // falls back to the coloured cube path.
            add(&format!("{p}_top"));
        } else if p.ends_with("_stairs") {
            add(&format!("{p}_inner"));
            add(&format!("{p}_outer"));
        } else if p.ends_with("_fence_gate") {
            for suffix in ["_open", "_wall", "_wall_open"] {
                add(&format!("{p}{suffix}"));
            }
        } else if p.ends_with("_fence") {
            add(&format!("{p}_post"));
            if p.starts_with("bamboo") {
                for dir in ["north", "south", "east", "west"] {
                    add(&format!("{p}_side_{dir}"));
                }
            } else {
                add(&format!("{p}_side"));
            }
        } else if p.ends_with("_wall") {
            add(&format!("{p}_post"));
            add(&format!("{p}_side"));
            add(&format!("{p}_side_tall"));
        } else if p.ends_with("_door") {
            for half in ["bottom", "top"] {
                for hinge in ["left", "right"] {
                    add(&format!("{p}_{half}_{hinge}"));
                    add(&format!("{p}_{half}_{hinge}_open"));
                }
            }
        } else if p.ends_with("_trapdoor") {
            add(&format!("{p}_bottom"));
            add(&format!("{p}_top"));
            add(&format!("{p}_open"));
        } else if p.ends_with("_button") {
            add(&format!("{p}_pressed"));
        } else if p.ends_with("_pressure_plate") {
            add(&format!("{p}_down"));
        } else if p.ends_with("_hanging_sign") {
            if !p.contains("_wall_hanging_sign") {
                for i in 0..4 {
                    add(&format!("{p}_rot_{i}"));
                    add(&format!("{p}_attached_rot_{i}"));
                }
            }
        } else if p.ends_with("_sign") {
            if !p.contains("_wall_sign") {
                for i in 0..4 {
                    add(&format!("{p}_rot_{i}"));
                }
            }
        } else if p.ends_with("_pane") {
            for suffix in ["post", "side", "side_alt", "noside", "noside_alt"] {
                add(&format!("{p}_{suffix}"));
            }
        } else if p.ends_with("_bars") {
            for suffix in ["cap", "cap_alt", "post", "post_ends", "side", "side_alt"] {
                add(&format!("{p}_{suffix}"));
            }
        } else if p.ends_with("_bulb") {
            add(&format!("{p}_lit"));
            add(&format!("{p}_powered"));
            add(&format!("{p}_lit_powered"));
        } else if p.ends_with("_lantern") && p != "jack_o_lantern" && p != "sea_lantern" {
            add(&format!("{p}_hanging"));
        } else if p.ends_with("lightning_rod") {
            if p == "lightning_rod" {
                add(&format!("{p}_on"));
            }
            add("lightning_rod_on");
        } else if p.ends_with("_sensor") {
            add(&format!("{p}_active"));
            add(&format!("{p}_inactive"));
        } else if p.ends_with("_shelf") {
            for suffix in ["center", "left", "right", "unconnected", "unpowered"] {
                add(&format!("{p}_{suffix}"));
            }
        } else if p.ends_with("_command_block") || p == "command_block" {
            add(&format!("{p}_conditional"));
        } else if p.ends_with("_log") {
            if p.contains("cherry") {
                add(&format!("{p}_x"));
                add(&format!("{p}_y"));
                add(&format!("{p}_z"));
            } else {
                add(&format!("{p}_horizontal"));
            }
        } else if p.ends_with("_block") && p.contains("bamboo") {
            add(&format!("{p}_x"));
            add(&format!("{p}_y"));
            add(&format!("{p}_z"));
        } else if p.ends_with("_rail") || p == "rail" {
            add(&format!("{p}_raised_ne"));
            add(&format!("{p}_raised_sw"));
            if p == "rail" {
                add(&format!("{p}_corner"));
            } else {
                add(&format!("{p}_on"));
                add(&format!("{p}_on_raised_ne"));
                add(&format!("{p}_on_raised_sw"));
            }
        } else if p.ends_with("_furnace") {
            add(&format!("{p}_on"));
        } else if p == "snow" {
            add("snow_block");
            for height in [2, 4, 6, 8, 10, 12, 14] {
                add(&format!("snow_height{height}"));
            }
        } else if p == "frosted_ice" {
            for stage in 0..4 {
                add(&format!("{p}_{stage}"));
            }
        } else if matches!(p, "leaf_litter" | "pink_petals" | "wildflowers") {
            for count in 1..5 {
                add(&format!("{p}_{count}"));
            }
        } else if p == "respawn_anchor" {
            for charge in 0..5 {
                add(&format!("{p}_{charge}"));
            }
        } else if p == "shelf_mushroom" {
            for stage in 0..2 {
                add(&format!("{p}_stage{stage}"));
            }
        } else if p == "cocoa" {
            for stage in 0..3 {
                add(&format!("{p}_stage{stage}"));
            }
        } else if p == "torchflower_crop" {
            for stage in 0..2 {
                add(&format!("{p}_stage{stage}"));
            }
        } else if p == "nether_wart" {
            for stage in 0..3 {
                add(&format!("{p}_stage{stage}"));
            }
        } else if p == "sweet_berry_bush" {
            for stage in 0..4 {
                add(&format!("{p}_stage{stage}"));
            }
        } else if p == "beetroots" || p == "carrots" || p == "potatoes" || p == "wheat" {
            for stage in 0..4 {
                add(&format!("{p}_stage{stage}"));
            }
        } else if p == "melon_stem" || p == "pumpkin_stem" {
            for stage in 0..8 {
                add(&format!("{p}_stage{stage}"));
            }
        } else if p.ends_with("_crops") {
            for stage in 0..8 {
                add(&format!("{p}_stage{stage}"));
            }
        } else if p == "pitcher_crop" {
            for half in ["bottom", "top"] {
                for stage in 0..5 {
                    add(&format!("{p}_{half}_stage_{stage}"));
                }
            }
        } else if p == "powder_snow_cauldron" || p == "water_cauldron" {
            add(&format!("{p}_level1"));
            add(&format!("{p}_level2"));
            add(&format!("{p}_full"));
        } else if p == "small_dripleaf" {
            add(&format!("{p}_top"));
            add(&format!("{p}_bottom"));
        } else if p == "scaffolding" {
            add(&format!("{p}_stable"));
            add(&format!("{p}_unstable"));
        } else if p == "suspicious_gravel" || p == "suspicious_sand" {
            for stage in 0..4 {
                add(&format!("{p}_{stage}"));
            }
        } else if p == "light" {
            for level in 0..16 {
                add(&format!("{p}_{level:02}"));
            }
        } else if p == "sulfur_spike" {
            for direction in ["up", "down"] {
                for kind in ["tip_merge", "tip", "frustum", "middle", "base"] {
                    add(&format!("{p}_{direction}_{kind}"));
                }
            }
        } else if p.starts_with("tall_") && p != "tall_dry_grass"
            || matches!(
                p,
                "large_fern" | "lilac" | "peony" | "rose_bush" | "sunflower" | "pitcher_plant"
            )
        {
            add(&format!("{p}_top"));
            add(&format!("{p}_bottom"));
        } else if p == "turtle_egg" {
            for crack in ["slightly_cracked_", "very_cracked_"] {
                add(&format!("{crack}turtle_egg"));
            }
            for count in ["two_", "three_", "four_"] {
                for crack in ["", "slightly_cracked_", "very_cracked_"] {
                    add(&format!("{count}{crack}turtle_eggs"));
                }
            }
        } else if p == "sea_pickle" {
            add("dead_sea_pickle");
            for count in ["two_", "three_", "four_"] {
                add(&format!("{count}sea_pickles"));
                add(&format!("{count}dead_sea_pickles"));
            }
        } else if p == "redstone_wire" {
            for suffix in ["dot", "side0", "side1", "side_alt0", "side_alt1", "up"] {
                add(&format!("redstone_dust_{suffix}"));
            }
        } else if p == "repeater" {
            for ticks in 1..5 {
                let base = format!("repeater_{ticks}tick");
                add(&base);
                for on in ["", "_on"] {
                    for locked in ["", "_locked"] {
                        add(&format!("{base}{on}{locked}"));
                    }
                }
            }
        } else if p == "comparator" {
            add(&format!("{p}_on"));
            add(&format!("{p}_subtract"));
            add(&format!("{p}_on_subtract"));
        } else if matches!(p, "dispenser" | "dropper") {
            add(&format!("{p}_vertical"));
        } else if p == "barrel" {
            add(&format!("{p}_open"));
        } else if p == "campfire" || p == "soul_campfire" {
            add("campfire_off");
        } else if matches!(p, "bee_nest" | "beehive") {
            add(&format!("{p}_empty"));
            add(&format!("{p}_honey"));
        } else if p == "bubble_column" {
            add("water");
        } else if matches!(p, "cave_air" | "void_air") {
            add("air");
        } else if p == "bell" {
            for suffix in ["between_walls", "ceiling", "floor", "wall"] {
                add(&format!("{p}_{suffix}"));
            }
        } else if p == "big_dripleaf" {
            add(&format!("{p}_full_tilt"));
            add(&format!("{p}_partial_tilt"));
        } else if p == "cake" {
            for slice in 1..7 {
                add(&format!("{p}_slice{slice}"));
            }
        } else if p == "composter" {
            for level in 1..8 {
                add(&format!("{p}_contents{level}"));
            }
            add(&format!("{p}_contents_ready"));
        } else if p == "crafter" {
            add(&format!("{p}_crafting"));
            add(&format!("{p}_crafting_triggered"));
            add(&format!("{p}_triggered"));
        } else if p == "creaking_heart" {
            for state in ["awake", "dormant"] {
                add(&format!("{p}_{state}"));
                add(&format!("{p}_{state}_horizontal"));
            }
            add(&format!("{p}_horizontal"));
        } else if p == "daylight_detector" {
            add(&format!("{p}_inverted"));
        } else if matches!(p, "bedrock" | "deepslate") {
            add(&format!("{p}_mirrored"));
        } else if p == "brewing_stand" {
            for n in 0..3 {
                add(&format!("{p}_bottle{n}"));
                add(&format!("{p}_empty{n}"));
            }
        } else if p == "chiseled_bookshelf" {
            for occupied in ["empty", "occupied"] {
                for half in ["top", "bottom"] {
                    for slot in ["left", "mid", "right"] {
                        add(&format!("{p}_{occupied}_slot_{half}_{slot}"));
                    }
                }
            }
        } else if p == "chorus_plant" {
            add(&format!("{p}_side"));
            add(&format!("{p}_noside"));
            for n in 1..4 {
                add(&format!("{p}_noside{n}"));
            }
        } else if p == "chorus_flower" {
            add(&format!("{p}_dead"));
        } else if p == "fire" || p == "soul_fire" {
            let kinds: &[&str] = if p == "soul_fire" {
                &["floor", "side", "side_alt"]
            } else {
                &["floor", "side", "side_alt", "up", "up_alt"]
            };
            for kind in kinds {
                for frame in 0..2 {
                    add(&format!("{p}_{kind}{frame}"));
                }
            }
        } else if matches!(p, "glow_item_frame" | "item_frame") {
            add(&format!("{p}_map"));
        } else if p == "nether_portal" {
            add(&format!("{p}_ns"));
            add(&format!("{p}_ew"));
        } else if p == "end_portal_frame" {
            add(&format!("{p}_filled"));
        } else if p == "farmland" {
            add(&format!("{p}_moist"));
        } else if p == "dried_ghast" {
            for hydration in 0..4 {
                add(&format!("{p}_hydration_{hydration}"));
            }
        } else if p == "pointed_dripstone" {
            for direction in ["up", "down"] {
                for kind in ["tip_merge", "tip", "frustum", "middle", "base"] {
                    add(&format!("{p}_{direction}_{kind}"));
                }
            }
        } else if p == "bamboo" {
            add(&format!("{p}_large_leaves"));
            add(&format!("{p}_small_leaves"));
            for height in 1..5 {
                for age in 0..2 {
                    add(&format!("{p}{height}_age{age}"));
                }
            }
        }
    }
    out.into_iter().collect()
}

/// Naming heuristic used when a block has no blockstate resource available.
pub fn heuristic_models_for_block(block_id: &str) -> Vec<String> {
    let mut out = candidate_models_for_block(block_id);
    // Keep only the core model and its closest structural variants for the
    // fallback path; all candidates were already requested at registration.
    let base = if block_id.contains(':') {
        block_id.to_string()
    } else {
        format!("minecraft:{block_id}")
    };
    let (ns, path) = match base.split_once(':') {
        Some(parts) => parts,
        None => return out,
    };
    let keep_prefix = format!("{ns}:block/{path}");
    out.retain(|m| {
        m.starts_with(&keep_prefix)
            || m == &format!("{ns}:block/banner")
            || m == &format!("{ns}:block/skull")
    });
    if !out.iter().any(|m| m == &keep_prefix) {
        out.insert(0, keep_prefix);
    }
    out
}

fn canonical_state_string(host: &dyn ClientHost, raw: &str) -> String {
    host.block_state_id(raw)
        .and_then(|state| host.block_state_string(state))
        .unwrap_or_else(|| raw.to_string())
}

fn fallback_parts(block_id: &str) -> Vec<ModelPart> {
    let (ns, path) = block_id.split_once(':').unwrap_or(("minecraft", block_id));
    vec![ModelPart::new(format!("{ns}:block/{path}"), 0, 0, 0)]
}

fn blockstate_resource_id(block_id: &str) -> Option<Identifier> {
    let with_ns = if block_id.contains(':') {
        block_id.to_string()
    } else {
        format!("minecraft:{block_id}")
    };
    let (ns, path) = with_ns.split_once(':')?;
    Identifier::parse(&format!("{ns}:blockstates/{path}.json")).ok()
}

fn load_blockstate(host: &dyn ClientHost, block_id: &str) -> Option<BlockstateDef> {
    let resource_id = blockstate_resource_id(block_id)?;
    let bytes = host.resource(PackType::ClientResources, &resource_id)?;
    let text = String::from_utf8(bytes).ok()?;
    let root = parse_json(&text).ok()?;
    parse_blockstate_def(&root)
}

fn turn_quarters(value: Option<&Json>) -> u8 {
    let angle = value.and_then(|v| v.as_i64()).unwrap_or(0).rem_euclid(360);
    ((angle / 90) % 4) as u8
}

fn parse_model_part(value: &Json) -> Option<ModelPart> {
    let model = value.get_str("model")?.trim();
    if model.is_empty() {
        return None;
    }
    let model = if model.contains(':') {
        model.to_string()
    } else {
        format!("minecraft:{model}")
    };
    Some(ModelPart::new(
        model,
        turn_quarters(value.get("x")),
        turn_quarters(value.get("y")),
        turn_quarters(value.get("z")),
    ))
}

fn first_model_part(value: &Json) -> Option<ModelPart> {
    match value {
        Json::Object(_) => parse_model_part(value),
        Json::Array(items) => items.iter().find_map(parse_model_part),
        _ => None,
    }
}

fn parse_variant_key(key: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for pair in key.split(',') {
        let pair = pair.trim();
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            out.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    out
}

fn parse_terms(value: &Json) -> Vec<(String, bool)> {
    let text = match value {
        Json::Bool(b) => return vec![(if *b { "true".into() } else { "false".into() }, false)],
        Json::String(s) => s.clone(),
        Json::Int(v) => v.to_string(),
        _ => return Vec::new(),
    };
    text.split('|')
        .filter_map(|raw| {
            let raw = raw.trim();
            if raw.is_empty() {
                return None;
            }
            if let Some(rest) = raw.strip_prefix('!') {
                Some((rest.trim().to_string(), true))
            } else {
                Some((raw.to_string(), false))
            }
        })
        .collect()
}

fn parse_cond(value: &Json) -> Option<Cond> {
    let Json::Object(fields) = value else {
        return None;
    };
    if let Some(or_value) = value.get("OR") {
        let items = or_value.as_array()?;
        return Some(Cond::Or(items.iter().filter_map(parse_cond).collect()));
    }
    if let Some(and_value) = value.get("AND") {
        let items = and_value.as_array()?;
        return Some(Cond::And(items.iter().filter_map(parse_cond).collect()));
    }
    let mut props = Vec::new();
    for (key, val) in fields {
        let terms = parse_terms(val);
        if !terms.is_empty() {
            props.push((key.clone(), terms));
        }
    }
    Some(Cond::Props(props))
}

fn parse_blockstate_def(root: &Json) -> Option<BlockstateDef> {
    if let Some(Json::Object(variants)) = root.get("variants") {
        let mut list = Vec::new();
        for (key, value) in variants {
            if let Some(part) = first_model_part(value) {
                list.push((parse_variant_key(key), part));
            }
        }
        if !list.is_empty() {
            return Some(BlockstateDef::Variants(list));
        }
    }
    if let Some(Json::Array(selectors)) = root.get("multipart") {
        let mut list = Vec::new();
        for selector in selectors {
            let cond = match selector.get("when") {
                Some(when) => Some(parse_cond(when)?),
                None => None,
            };
            let Some(apply) = selector.get("apply") else {
                continue;
            };
            if let Some(part) = first_model_part(apply) {
                list.push((cond, part));
            }
        }
        if !list.is_empty() {
            return Some(BlockstateDef::Multipart(list));
        }
    }
    None
}

fn eval_cond(cond: &Cond, props: &BTreeMap<String, String>) -> bool {
    match cond {
        Cond::And(list) => list.iter().all(|c| eval_cond(c, props)),
        Cond::Or(list) => list.iter().any(|c| eval_cond(c, props)),
        Cond::Props(items) => items.iter().all(|(key, terms)| {
            let Some(actual) = props.get(key) else {
                return false;
            };
            terms
                .iter()
                .any(|(value, negated)| (actual == value) ^ *negated)
        }),
    }
}

fn resolve_def(def: &BlockstateDef, props: &BTreeMap<String, String>) -> Vec<ModelPart> {
    match def {
        BlockstateDef::Variants(variants) => {
            let mut best: Option<(usize, usize, &ModelPart)> = None;
            for (pairs, part) in variants {
                let mut matches = true;
                let mut score = 0usize;
                for (key, value) in pairs {
                    match props.get(key) {
                        Some(actual) if actual == value => score += 1,
                        _ => {
                            matches = false;
                            break;
                        }
                    }
                }
                if !matches {
                    continue;
                }
                let exact = pairs.len() == props.len();
                let better = match best {
                    None => true,
                    Some((best_score, best_exact, _)) => {
                        (exact && best_exact == 0)
                            || (exact == (best_exact == 1) && score > best_score)
                    }
                };
                if better {
                    best = Some((score, usize::from(exact), part));
                }
            }
            best.map(|(_, _, part)| vec![part.clone()])
                .unwrap_or_default()
        }
        BlockstateDef::Multipart(selectors) => {
            let mut parts = Vec::new();
            for (cond, part) in selectors {
                let include = cond
                    .as_ref()
                    .map(|c| eval_cond(c, props))
                    .unwrap_or(true);
                if include {
                    parts.push(part.clone());
                }
            }
            parts
        }
    }
}

/// Blockstate rotation matrix (X, Y, Z quarter turns), matching vanilla's
/// blockstate rotation order.
pub(crate) fn rotation_matrix(x: u8, y: u8, z: u8) -> [[f64; 3]; 3] {
    let mut rows = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for (axis, turns) in [x % 4, y % 4, z % 4].into_iter().enumerate() {
        for _ in 0..turns {
            let a = (axis + 1) % 3;
            let b = (axis + 2) % 3;
            let old = rows[a];
            rows[a] = rows[b];
            rows[b] = [-old[0], -old[1], -old[2]];
        }
    }
    rows
}

/// 3x4 transform for `ModelInstance`, rotating around the block centre.
pub fn model_transform(part: &ModelPart) -> [f32; 12] {
    let m = rotation_matrix(part.x, part.y, part.z);
    let c = 0.5f64;
    let mut out = [0.0f32; 12];
    for row in 0..3 {
        for col in 0..3 {
            out[row * 4 + col] = m[row][col] as f32;
        }
        let rc = m[row][0] * c + m[row][1] * c + m[row][2] * c;
        out[row * 4 + 3] = (c - rc) as f32;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_identity_and_y_turns() {
        assert_eq!(
            rotation_matrix(0, 0, 0),
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]
        );
        let y1 = rotation_matrix(0, 1, 0);
        assert_eq!(y1[0], [-0.0, -0.0, -1.0]);
        assert_eq!(y1[1], [0.0, 1.0, 0.0]);
        assert_eq!(y1[2], [1.0, 0.0, 0.0]);
    }

    #[test]
    fn parses_variants_and_selects_exact_match() {
        let json = r#"{
            "variants": {
                "facing=east,half=bottom": {"model": "minecraft:block/oak_stairs"},
                "facing=north,half=top": {"model": "minecraft:block/oak_stairs_inner", "x": 180, "y": 90}
            }
        }"#;
        let root = parse_json(json).unwrap();
        let def = parse_blockstate_def(&root).unwrap();
        let mut props = BTreeMap::new();
        props.insert("facing".to_string(), "north".to_string());
        props.insert("half".to_string(), "top".to_string());
        let parts = resolve_def(&def, &props);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].model, "minecraft:block/oak_stairs_inner");
        assert_eq!((parts[0].x, parts[0].y), (2, 1));
    }

    #[test]
    fn evaluates_multipart_conditions() {
        let json = r#"{
            "multipart": [
                {"apply": {"model": "minecraft:block/oak_fence_post"}},
                {"when": {"north": "true"}, "apply": {"model": "minecraft:block/oak_fence_side"}},
                {"when": {"OR": [{"east": "true"}, {"west": "true"}]}, "apply": {"model": "minecraft:block/oak_fence_side", "y": 90}}
            ]
        }"#;
        let root = parse_json(json).unwrap();
        let def = parse_blockstate_def(&root).unwrap();
        let mut props = BTreeMap::new();
        props.insert("north".to_string(), "true".to_string());
        props.insert("east".to_string(), "false".to_string());
        props.insert("west".to_string(), "false".to_string());
        let parts = resolve_def(&def, &props);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].model, "minecraft:block/oak_fence_post");
        assert_eq!(parts[1].model, "minecraft:block/oak_fence_side");
        props.insert("east".to_string(), "true".to_string());
        let parts = resolve_def(&def, &props);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[2].y, 1);
    }

    #[test]
    fn candidate_naming_rules_cover_common_block_families() {
        let stairs = candidate_models_for_block("minecraft:oak_stairs");
        assert!(stairs.iter().any(|m| m == "minecraft:block/oak_stairs"));
        assert!(stairs.iter().any(|m| m == "minecraft:block/oak_stairs_inner"));
        assert!(stairs.iter().any(|m| m == "minecraft:block/oak_stairs_outer"));

        let slab = candidate_models_for_block("minecraft:oak_slab");
        assert!(slab.iter().any(|m| m == "minecraft:block/oak_slab"));
        assert!(slab.iter().any(|m| m == "minecraft:block/oak_slab_top"));

        let fence = candidate_models_for_block("minecraft:oak_fence");
        assert!(fence.iter().any(|m| m == "minecraft:block/oak_fence_post"));
        assert!(fence.iter().any(|m| m == "minecraft:block/oak_fence_side"));

        let door = candidate_models_for_block("minecraft:oak_door");
        assert!(door.iter().any(|m| m == "minecraft:block/oak_door_bottom_left_open"));
        assert!(door.iter().any(|m| m == "minecraft:block/oak_door_top_right"));

        let waxed = candidate_models_for_block("minecraft:waxed_oxidized_copper_door");
        assert!(waxed
            .iter()
            .any(|m| m == "minecraft:block/oxidized_copper_door_bottom_left"));

        let candle = candidate_models_for_block("minecraft:red_candle");
        assert!(candle
            .iter()
            .any(|m| m == "minecraft:block/red_candle_two_candles_lit"));

        let shelf = candidate_models_for_block("minecraft:oak_shelf");
        assert!(shelf.iter().any(|m| m == "minecraft:block/oak_shelf_unpowered"));

        let custom = candidate_models_for_block("mymod:my_stairs");
        assert!(custom.iter().any(|m| m == "mymod:block/my_stairs_inner"));
    }

    #[test]
    fn render_state_cache_is_cleared_on_reload_and_model_refresh() {
        let mut resolver = BlockModelResolver::new();
        let cached = Some(ResolvedRenderState {
            block_id: "minecraft:stone".into(),
            block_state: None,
            parts: Vec::new(),
        });
        resolver
            .render_states
            .insert("minecraft:stone".into(), cached.clone());
        assert!(resolver.render_states.contains_key("minecraft:stone"));
        resolver.clear();
        assert!(resolver.render_states.is_empty());

        resolver
            .render_states
            .insert("minecraft:stone".into(), cached);
        resolver.forget_model("minecraft:block/stone");
        assert!(resolver.render_states.is_empty());
    }

    #[test]
    fn transform_keeps_block_center() {
        let part = ModelPart::new("minecraft:block/oak_stairs".into(), 2, 1, 0);
        let t = model_transform(&part);
        for row in 0..3 {
            let p = [0.5, 0.5, 0.5];
            let v = t[row * 4] * p[0]
                + t[row * 4 + 1] * p[1]
                + t[row * 4 + 2] * p[2]
                + t[row * 4 + 3];
            assert!((v - 0.5).abs() < 1e-6, "row {row} -> {v}");
        }
    }
}
