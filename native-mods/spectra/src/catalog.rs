//! The picker and the saved selection share one list of block IDs. Resolve
//! names and icons only when the picker opens so they follow the active pack.
use mod_api::{ClientHost, Identifier, ItemKey};

const ORES: &[&str] = &[
    "diamond_ore", "deepslate_diamond_ore", "ancient_debris", "emerald_ore",
    "deepslate_emerald_ore", "gold_ore", "deepslate_gold_ore", "nether_gold_ore",
    "iron_ore", "deepslate_iron_ore", "copper_ore", "deepslate_copper_ore",
    "coal_ore", "deepslate_coal_ore", "lapis_ore", "deepslate_lapis_ore",
    "redstone_ore", "deepslate_redstone_ore", "nether_quartz_ore", "gilded_blackstone",
    "raw_iron_block", "raw_gold_block", "raw_copper_block",
];

const STORAGE: &[&str] = &[
    "chest", "trapped_chest", "ender_chest", "barrel", "shulker_box",
    "copper_chest", "exposed_copper_chest", "weathered_copper_chest", "oxidized_copper_chest",
    "waxed_copper_chest", "waxed_exposed_copper_chest", "waxed_weathered_copper_chest",
    "waxed_oxidized_copper_chest", "hopper", "dropper", "dispenser", "crafter",
    "brewing_stand", "chiseled_bookshelf", "jukebox", "decorated_pot", "lectern",
    "white_shulker_box", "orange_shulker_box", "magenta_shulker_box", "light_blue_shulker_box",
    "yellow_shulker_box", "lime_shulker_box", "pink_shulker_box", "gray_shulker_box",
    "light_gray_shulker_box", "cyan_shulker_box", "purple_shulker_box", "blue_shulker_box",
    "brown_shulker_box", "green_shulker_box", "red_shulker_box", "black_shulker_box",
    "oak_shelf", "spruce_shelf", "birch_shelf", "jungle_shelf", "acacia_shelf", "dark_oak_shelf",
    "mangrove_shelf", "cherry_shelf", "pale_oak_shelf", "bamboo_shelf", "crimson_shelf",
    "warped_shelf", "diamond_block", "emerald_block", "iron_block", "gold_block", "coal_block",
    "copper_block", "exposed_copper", "weathered_copper", "oxidized_copper", "waxed_copper_block",
    "waxed_exposed_copper", "waxed_weathered_copper", "waxed_oxidized_copper", "lapis_block",
    "redstone_block", "netherite_block", "quartz_block", "amethyst_block",
];

const FURNACES: &[&str] = &["furnace", "blast_furnace", "smoker"];
const GROUPS: [&[&str]; 3] = [ORES, STORAGE, FURNACES];

pub(super) fn valid(id: &str) -> bool {
    id.strip_prefix("minecraft:")
        .is_some_and(|path| GROUPS.iter().any(|group| group.contains(&path)))
}

#[derive(Clone)]
pub(super) struct Block {
    pub id: String,
    pub name: String,
    pub icon: Option<ItemKey>,
    pub group: usize,
}

impl Block {
    pub fn matches(&self, query: &str, group: usize) -> bool {
        if group != 0 && group != self.group {
            return false;
        }
        let query = query.trim();
        if query.is_empty() {
            return true;
        }
        // A partial name works across translations, e.g. "diamond deep" also
        // matches the ID of deepslate diamond ore in Indonesian.
        let query = query.to_lowercase();
        let name = self.name.to_lowercase();
        query.split_whitespace().all(|term| self.id.contains(term) || name.contains(term))
    }
}

pub(super) fn catalog(host: &dyn ClientHost) -> Vec<Block> {
    let mut blocks = Vec::new();
    for (index, group) in GROUPS.into_iter().enumerate() {
        for &path in group {
            let id = format!("minecraft:{path}");
            if host.block_key(&id).is_none() {
                continue;
            }
            let icon = Identifier::parse(&id).ok().and_then(|item| host.item_key(&item));
            let name = host.translate(&format!("block.minecraft.{path}"))
                .or_else(|| host.translate(&format!("item.minecraft.{path}")))
                .unwrap_or_else(|| path.replace('_', " "));
            blocks.push(Block { id, name, icon, group: index + 1 });
        }
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picker_accepts_localized_names_and_registry_terms_with_category_filters() {
        let entry = Block {
            id: "minecraft:deepslate_diamond_ore".into(),
            name: "Bijih Berlian Batu Sabak".into(),
            icon: None,
            group: 1,
        };
        assert!(entry.matches("   BERLIAN  bijih ", 0));
        assert!(entry.matches("diamond deep", 1));
        assert!(entry.matches("minecraft:deepslate_diamond_ore", 1));
        assert!(!entry.matches("berlian", 2));
        assert!(!entry.matches("diamond gold", 1));
    }
}
