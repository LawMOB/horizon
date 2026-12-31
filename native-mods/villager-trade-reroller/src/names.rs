//! `Text`, `SearchNames`, `TradeCatalog` and `Workstation`.

use crate::config::{Kind, Target};
use mod_api::{ClientHost, Text};

/// `Component.translatable(..).getString()` with `%s`, `%N$s` and `%%`.
pub fn format(template: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut chars = template.chars().peekable();
    let mut next = 0;
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut index = String::new();
        while chars.peek().is_some_and(char::is_ascii_digit) {
            index.extend(chars.next());
        }
        if !index.is_empty() {
            chars.next(); // '$'
        }
        match chars.next() {
            Some('%') => out.push('%'),
            Some('s') => {
                let at = index.parse::<usize>().map_or_else(
                    |_| {
                        next += 1;
                        next - 1
                    },
                    |i| i.saturating_sub(1),
                );
                out.push_str(args.get(at).copied().unwrap_or(""));
            }
            other => {
                out.push('%');
                out.extend(other);
            }
        }
    }
    out
}

pub fn lookup(host: &dyn ClientHost, key: &str) -> String {
    host.translate(key).unwrap_or_else(|| key.to_owned())
}

/// `Text.str`: a `villager-reroll.` string.
pub fn tr(host: &dyn ClientHost, key: &str, args: &[&str]) -> String {
    format(&lookup(host, &format!("villager-reroll.{key}")), args)
}

/// `Text.tr` as a component.
pub fn component(key: &str, args: &[&str]) -> Text {
    Text::translate(format!("villager-reroll.{key}"), args.iter().map(|a| Text::literal(*a)).collect())
}

pub struct Workstation {
    pub id: &'static str,
    pub profession: &'static str,
}

pub const WORKSTATIONS: [Workstation; 13] = {
    macro_rules! w {
        ($id:literal, $profession:literal) => {
            Workstation { id: $id, profession: $profession }
        };
    }
    [
        w!("lectern", "librarian"),
        w!("composter", "farmer"),
        w!("barrel", "fisherman"),
        w!("fletching_table", "fletcher"),
        w!("loom", "shepherd"),
        w!("blast_furnace", "armorer"),
        w!("smithing_table", "toolsmith"),
        w!("grindstone", "weaponsmith"),
        w!("brewing_stand", "cleric"),
        w!("cauldron", "leatherworker"),
        w!("stonecutter", "mason"),
        w!("cartography_table", "cartographer"),
        w!("smoker", "butcher"),
    ]
};

pub fn workstation_item(item: &str) -> Option<&'static Workstation> {
    let id = item.strip_prefix("minecraft:")?;
    WORKSTATIONS.iter().find(|w| w.id == id)
}

impl Workstation {
    pub fn from(id: &str) -> &'static Workstation {
        WORKSTATIONS.iter().find(|w| w.id == id).unwrap_or(&WORKSTATIONS[0])
    }
    pub fn index(&self) -> usize {
        WORKSTATIONS.iter().position(|w| w.id == self.id).unwrap_or(0)
    }
    /// The block's and its item's registry id.
    pub fn block(&self) -> String {
        format!("minecraft:{}", self.id)
    }
    pub fn name(&self, host: &dyn ClientHost) -> String {
        lookup(host, &format!("block.minecraft.{}", self.id))
    }
}

/// `Identifier.tryParse`, answering the full `namespace:path`.
pub fn identifier(text: &str) -> Option<String> {
    let (namespace, path) = text.split_once(':').unwrap_or(("minecraft", text));
    let namespace = if namespace.is_empty() { "minecraft" } else { namespace };
    let ok = |s: &str, slash: bool| {
        s.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b) || (slash && b == b'/')
        })
    };
    (ok(namespace, false) && ok(path, true) && !path.is_empty()).then(|| format!("{namespace}:{path}"))
}

/// `SearchNames.name`.
pub fn name(host: &dyn ClientHost, id: &str, enchantment: bool) -> String {
    let key = identifier(id);
    if let Some((namespace, path)) = key.as_deref().and_then(|k| k.split_once(':')) {
        let path_key = path.replace('/', ".");
        // Enchantments are only named with a level; the title screen shows the capitalised id.
        let prefixes: &[&str] = match enchantment {
            true if host.local_player().is_none() => &[],
            true => &["enchantment"],
            false => &["item", "block"],
        };
        for prefix in prefixes {
            if let Some(found) = host.translate(&format!("{prefix}.{namespace}.{path_key}")) {
                return found;
            }
        }
    }
    let value = key.as_deref().and_then(|k| k.split_once(':')).map_or(id, |(_, p)| p);
    value
        .split('_')
        .map(|s| {
            let mut c = s.chars();
            c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn level(host: &dyn ClientHost, level: i32) -> String {
    lookup(host, &format!("enchantment.level.{level}"))
}

/// `SearchNames.target` (the wanted level) and `found` (the level seen).
pub fn target(host: &dyn ClientHost, t: &Target) -> String {
    named(host, t, t.min_level)
}
pub fn found(host: &dyn ClientHost, t: &Target) -> String {
    named(host, t, t.best_level)
}
fn named(host: &dyn ClientHost, t: &Target, at: i32) -> String {
    let enchantment = t.kind == Kind::Enchantment;
    let mut out = name(host, t.target_id(), enchantment);
    if enchantment {
        out.push(' ');
        out.push_str(&level(host, at));
    }
    out
}

pub fn matches(host: &dyn ClientHost, id: &str, query: &str, enchantment: bool) -> bool {
    let q = query.trim().to_lowercase();
    id.to_lowercase().contains(&q) || name(host, id, enchantment).to_lowercase().contains(&q)
}

pub fn resolve(host: &dyn ClientHost, input: &str, ids: &[String], enchantment: bool) -> String {
    let input = input.trim();
    if let Some(key) = identifier(input)
        && ids.contains(&key)
    {
        return key;
    }
    let lower = input.to_lowercase();
    let mut found = ids.iter().filter(|s| name(host, s, enchantment).to_lowercase() == lower);
    match (found.next(), found.next()) {
        (Some(one), None) => one.clone(),
        _ => input.to_owned(),
    }
}

/// `TradeCatalog.Entry`. The original ships these as `novice-trades.json`; here they come from the game's data.
#[derive(Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub item: String,
    pub payment: String,
    pub cost: i32,
    pub quantity: i32,
    pub second: String,
    pub second_cost: i32,
}

impl Entry {
    pub fn target(&self) -> Target {
        Target {
            kind: Kind::Item,
            item_id: self.item.clone(),
            payment_item_id: self.payment.clone(),
            max_emerald_cost: self.cost,
            min_quantity: self.quantity,
            second_payment_item_id: self.second.clone(),
            max_second_payment: self.second_cost.max(1),
            ..Target::default()
        }
    }
    pub fn label(&self, host: &dyn ClientHost) -> String {
        let second = if self.second.is_empty() {
            String::new()
        } else {
            format!(" + {} {}", self.second_cost, name(host, &self.second, false))
        };
        format!(
            "{} {}{second} → {} {}",
            self.cost,
            name(host, &self.payment, false),
            self.quantity,
            name(host, &self.item, false)
        )
    }
}

/// The title can appear before Horizon has joined its world tables. Only use the
/// packaged list in that interval, never instead of the active world's trade sets.
pub fn bundled_catalog(profession: &str) -> Vec<Entry> {
    #[derive(serde::Deserialize)]
    struct Row {
        profession: String,
        #[serde(flatten)]
        entry: Entry,
    }
    static ROWS: std::sync::OnceLock<Vec<Row>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| {
        serde_json::from_str(include_str!("../assets/villager-reroll/novice-trades.json"))
            .expect("bundled novice trades")
    }).iter().filter(|r| r.profession == profession).map(|r| r.entry.clone()).collect()
}

pub const VANILLA_ENCHANTMENTS: [&str; 43] = [
    "aqua_affinity", "bane_of_arthropods", "binding_curse", "blast_protection", "breach",
    "channeling", "density", "depth_strider", "efficiency", "feather_falling", "fire_aspect",
    "fire_protection", "flame", "fortune", "frost_walker", "impaling", "infinity", "knockback",
    "looting", "loyalty", "luck_of_the_sea", "lure", "lunge", "mending", "multishot", "piercing",
    "power", "projectile_protection", "protection", "punch", "quick_charge", "respiration",
    "riptide", "sharpness", "silk_touch", "smite", "soul_speed", "sweeping_edge", "swift_sneak",
    "thorns", "unbreaking", "vanishing_curse", "wind_burst",
];
