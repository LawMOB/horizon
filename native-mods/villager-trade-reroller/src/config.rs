//! `RerollerConfig`, `SearchTarget`, `WishlistStore` and `ConfigFiles`.

use mod_api::{ClientHost, ConfigPath};
use serde::Serialize;
use serde_json::Value;

pub const CONFIG_FILE: &str = "villager-reroll.json";
pub const NOT_SET: i32 = i32::MIN;
pub const STATIONS: [&str; 13] = [
    "lectern",
    "composter",
    "barrel",
    "fletching_table",
    "loom",
    "blast_furnace",
    "smithing_table",
    "grindstone",
    "brewing_stand",
    "cauldron",
    "stonecutter",
    "cartography_table",
    "smoker",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Kind {
    #[default]
    Enchantment,
    Item,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Status {
    #[default]
    Active,
    Found,
    Acquired,
    Ignored,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::Found => "found",
            Status::Acquired => "acquired",
            Status::Ignored => "ignored",
        }
    }
}

/// `SearchTarget` / `RerollerConfig.EnchantTarget`. Field order is Gson's.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub kind: Kind,
    pub status: Status,
    pub workstation: String,
    pub enchantment_id: String,
    pub min_level: i32,
    pub max_emerald_cost: i32,
    pub item_id: String,
    pub payment_item_id: String,
    pub min_quantity: i32,
    pub second_payment_item_id: String,
    pub max_second_payment: i32,
    pub best_price: i32,
    pub previous_best_price: i32,
    pub previous_best_quantity: i32,
    pub vanilla_base_minimum: i32,
    pub best_quantity: i32,
    pub best_level: i32,
    pub best_second_price: i32,
    pub best_description: String,
}

impl Default for Target {
    fn default() -> Self {
        Self {
            kind: Kind::Enchantment,
            status: Status::Active,
            workstation: String::new(),
            enchantment_id: String::new(),
            min_level: 1,
            max_emerald_cost: 64,
            item_id: "minecraft:emerald".into(),
            payment_item_id: "minecraft:emerald".into(),
            min_quantity: 1,
            second_payment_item_id: String::new(),
            max_second_payment: 64,
            best_price: -1,
            previous_best_price: -1,
            previous_best_quantity: 1,
            vanilla_base_minimum: -1,
            best_quantity: 1,
            best_level: 0,
            best_second_price: 0,
            best_description: String::new(),
        }
    }
}

impl Target {
    pub fn book(enchantment: &str, level: i32, cost: i32) -> Self {
        Self { enchantment_id: enchantment.into(), min_level: level, max_emerald_cost: cost, ..Self::default() }
    }
    pub fn applies_to(&self, station: &str) -> bool {
        self.workstation.is_empty() || self.workstation == station
    }
    pub fn target_id(&self) -> &str {
        match self.kind {
            Kind::Item => &self.item_id,
            Kind::Enchantment => &self.enchantment_id,
        }
    }
    pub fn active(&self) -> bool {
        self.status == Status::Active
    }
    pub fn better(&self, price: i32, quantity: i32, level: i32, second_price: i32) -> bool {
        if self.best_price < 0 {
            return true;
        }
        // Never trade away enchantment quality or increase the secondary cost for a purported improvement.
        level >= self.best_level
            && second_price <= self.best_second_price
            && i64::from(price) * i64::from(self.best_quantity) < i64::from(self.best_price) * i64::from(quantity)
    }
    pub fn record(&mut self, price: i32, quantity: i32, level: i32, second_price: i32, description: &str) {
        self.previous_best_price = self.best_price;
        self.previous_best_quantity = self.best_quantity;
        self.best_price = price;
        self.best_quantity = quantity;
        self.best_level = level;
        self.best_second_price = second_price;
        self.best_description = description.into();
        self.status = Status::Found;
    }
    pub fn reset(&mut self) {
        self.best_price = -1;
        self.previous_best_price = -1;
        self.previous_best_quantity = 1;
        self.vanilla_base_minimum = -1;
        self.best_quantity = 1;
        self.best_level = 0;
        self.best_second_price = 0;
        self.best_description = String::new();
        self.status = Status::Active;
    }
    pub fn normalize(&mut self) {
        self.min_level = self.min_level.max(1);
        self.min_quantity = self.min_quantity.max(1);
        self.max_emerald_cost = self.max_emerald_cost.max(1);
        self.max_second_payment = self.max_second_payment.max(1);
        self.best_quantity = self.best_quantity.max(1);
    }

    /// Gson's reading: a missing field keeps its default, a null one too (`normalize`).
    pub fn from_json(value: &Value) -> Result<Self, ()> {
        let object = value.as_object().ok_or(())?;
        let mut t = Self::default();
        for (key, v) in object {
            match key.as_str() {
                "kind" => {
                    t.kind = match v.as_str() {
                        Some("ITEM") => Kind::Item,
                        _ => Kind::Enchantment,
                    }
                }
                "status" => {
                    t.status = match v.as_str() {
                        Some("FOUND") => Status::Found,
                        Some("ACQUIRED") => Status::Acquired,
                        Some("IGNORED") => Status::Ignored,
                        _ => Status::Active,
                    }
                }
                "workstation" => string(v, &mut t.workstation, "")?,
                "enchantmentId" => string(v, &mut t.enchantment_id, "")?,
                "minLevel" => int(v, &mut t.min_level)?,
                "maxEmeraldCost" => int(v, &mut t.max_emerald_cost)?,
                "itemId" => string(v, &mut t.item_id, "minecraft:emerald")?,
                "paymentItemId" => string(v, &mut t.payment_item_id, "minecraft:emerald")?,
                "minQuantity" => int(v, &mut t.min_quantity)?,
                "secondPaymentItemId" => string(v, &mut t.second_payment_item_id, "")?,
                "maxSecondPayment" => int(v, &mut t.max_second_payment)?,
                "bestPrice" => int(v, &mut t.best_price)?,
                "previousBestPrice" => int(v, &mut t.previous_best_price)?,
                "previousBestQuantity" => int(v, &mut t.previous_best_quantity)?,
                "vanillaBaseMinimum" => int(v, &mut t.vanilla_base_minimum)?,
                "bestQuantity" => int(v, &mut t.best_quantity)?,
                "bestLevel" => int(v, &mut t.best_level)?,
                "bestSecondPrice" => int(v, &mut t.best_second_price)?,
                "bestDescription" => string(v, &mut t.best_description, "")?,
                _ => {}
            }
        }
        t.normalize();
        Ok(t)
    }
}

fn string(v: &Value, out: &mut String, null: &str) -> Result<(), ()> {
    *out = match v {
        Value::String(s) => s.clone(),
        Value::Null => null.into(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return Err(()),
    };
    Ok(())
}
fn int(v: &Value, out: &mut i32) -> Result<(), ()> {
    let n = match v {
        Value::Null => return Ok(()),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)),
        Value::String(s) => s.parse::<i64>().ok(),
        _ => None,
    };
    *out = n.and_then(|n| i32::try_from(n).ok()).ok_or(())?;
    Ok(())
}
fn double(v: &Value, out: &mut f64) -> Result<(), ()> {
    *out = match v {
        Value::Null => return Ok(()),
        Value::Number(n) => n.as_f64().ok_or(())?,
        Value::String(s) => s.parse().map_err(|_| ())?,
        _ => return Err(()),
    };
    Ok(())
}
fn boolean(v: &Value, out: &mut bool) -> Result<(), ()> {
    *out = match v {
        Value::Null => return Ok(()),
        Value::Bool(b) => *b,
        Value::String(s) => s.eq_ignore_ascii_case("true"),
        _ => return Err(()),
    };
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Wishlist {
    pub format: i32,
    pub name: String,
    pub workstation: String,
    pub targets: Vec<Target>,
}

impl Wishlist {
    fn from_json(value: &Value) -> Result<Self, ()> {
        let object = value.as_object().ok_or(())?;
        let mut p = Self { format: 1, name: String::new(), workstation: "lectern".into(), targets: Vec::new() };
        for (key, v) in object {
            match key.as_str() {
                "format" => int(v, &mut p.format)?,
                "name" => string(v, &mut p.name, "")?,
                "workstation" => string(v, &mut p.workstation, "")?,
                "targets" => {
                    for t in v.as_array().ok_or(())? {
                        p.targets.push(Target::from_json(t)?);
                    }
                }
                _ => {}
            }
        }
        Ok(p)
    }
}

/// Criteria only: no results.
pub fn criteria(source: &Target) -> Target {
    let mut t = Target {
        workstation: source.workstation.clone(),
        kind: source.kind,
        enchantment_id: source.enchantment_id.clone(),
        min_level: source.min_level,
        max_emerald_cost: source.max_emerald_cost,
        item_id: source.item_id.clone(),
        payment_item_id: source.payment_item_id.clone(),
        min_quantity: source.min_quantity,
        second_payment_item_id: source.second_payment_item_id.clone(),
        max_second_payment: source.max_second_payment,
        ..Target::default()
    };
    t.normalize();
    t
}

pub fn capture(name: &str, workstation: &str, targets: &[Target]) -> Result<Wishlist, ()> {
    // `String.length` counts UTF-16 units; `isBlank` is Unicode white space.
    if name.trim().is_empty() || name.encode_utf16().count() > 48 || name.chars().any(char::is_control) {
        return Err(());
    }
    let targets: Vec<Target> =
        targets.iter().filter(|t| !t.target_id().trim().is_empty()).map(criteria).collect();
    if targets.is_empty() || targets.len() > 100 {
        return Err(());
    }
    Ok(Wishlist { format: 1, name: name.trim().into(), workstation: workstation.into(), targets })
}

pub fn export(p: &Wishlist) -> Result<String, ()> {
    Ok(gson(&capture(&p.name, &p.workstation, &p.targets)?))
}

fn valid_id(id: &str) -> bool {
    let part = |s: &str, slash: bool| {
        !s.is_empty()
            && s.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b) || (slash && b == b'/')
            })
    };
    id.len() <= 256 && id.split_once(':').is_some_and(|(n, p)| part(n, false) && part(p, true))
}

pub fn parse(json: &str) -> Result<Wishlist, ()> {
    if json.encode_utf16().count() > 65536 {
        return Err(());
    }
    let value: Value = serde_json::from_str(json).map_err(|_| ())?;
    // Gson fills a missing name with "" and a missing format with 1; `capture` refuses the blank name.
    let p = Wishlist::from_json(&value)?;
    if p.format != 1 || p.targets.len() > 100 || !STATIONS.contains(&p.workstation.as_str()) {
        return Err(());
    }
    for t in &p.targets {
        if !valid_id(t.target_id())
            || !valid_id(&t.payment_item_id)
            || (!t.second_payment_item_id.is_empty() && !valid_id(&t.second_payment_item_id))
            || t.min_level > 255
            || t.min_quantity > 9999
            || t.max_emerald_cost > 9999
            || t.max_second_payment > 9999
        {
            return Err(());
        }
    }
    capture(&p.name, &p.workstation, &p.targets)
}

pub fn starters() -> Vec<Wishlist> {
    let books = |list: &[(&str, i32)]| -> Vec<Target> {
        list.iter().map(|(id, level)| Target::book(&format!("minecraft:{id}"), *level, 64)).collect()
    };
    let sticks = Target {
        kind: Kind::Item,
        payment_item_id: "minecraft:stick".into(),
        max_emerald_cost: 32,
        ..Target::default()
    };
    [
        capture(
            "Armor enchantments",
            "lectern",
            &books(&[("protection", 4), ("unbreaking", 3), ("mending", 1), ("feather_falling", 4)]),
        ),
        capture(
            "Tool enchantments",
            "lectern",
            &books(&[("efficiency", 5), ("unbreaking", 3), ("mending", 1), ("fortune", 3)]),
        ),
        capture("Emeralds for sticks", "fletching_table", &[sticks]),
    ]
    .into_iter()
    .filter_map(Result::ok)
    .collect()
}

pub fn valid_scale(value: f64) -> f64 {
    if value.is_finite() { value.clamp(0.5, 1.5) } else { 1.0 }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub targets: Vec<Target>,
    pub workstation: String,
    pub wishlists: Vec<Wishlist>,
    pub found_sound_enabled: bool,
    pub found_toast_enabled: bool,
    pub hud_details: bool,
    pub hud_scale: f64,
    pub hud_scale_x: f64,
    pub hud_scale_y: f64,
    pub hud_snap: bool,
    pub lectern_x: i32,
    pub lectern_y: i32,
    pub lectern_z: i32,
    pub close_delay_ticks: i32,
    pub retry_delay_ticks: i32,
    pub hud_enabled: bool,
    pub hud_x: f64,
    pub hud_y: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            workstation: "lectern".into(),
            wishlists: Vec::new(),
            found_sound_enabled: true,
            found_toast_enabled: true,
            hud_details: false,
            hud_scale: 1.0,
            hud_scale_x: 1.0,
            hud_scale_y: 1.0,
            hud_snap: false,
            lectern_x: NOT_SET,
            lectern_y: NOT_SET,
            lectern_z: NOT_SET,
            close_delay_ticks: 20,
            retry_delay_ticks: 40,
            hud_enabled: true,
            hud_x: 0.0,
            hud_y: 0.0,
        }
    }
}

impl Config {
    pub fn lectern(&self) -> Option<[i32; 3]> {
        (self.lectern_x != NOT_SET).then_some([self.lectern_x, self.lectern_y, self.lectern_z])
    }
    pub fn set_lectern(&mut self, pos: [i32; 3]) {
        [self.lectern_x, self.lectern_y, self.lectern_z] = pos;
    }
    pub fn clear_lectern(&mut self) {
        self.set_lectern([NOT_SET; 3]);
    }

    pub fn parse(text: &str) -> Result<Self, ()> {
        if text.trim().is_empty() {
            return Ok(Self::default()); // Gson answers null for an empty file.
        }
        let value: Value = serde_json::from_str(text).map_err(|_| ())?;
        if value.is_null() {
            return Ok(Self::default());
        }
        let object = value.as_object().ok_or(())?;
        let mut c = Self::default();
        for (key, v) in object {
            match key.as_str() {
                "targets" if !v.is_null() => {
                    for t in v.as_array().ok_or(())?.iter().filter(|t| !t.is_null()) {
                        c.targets.push(Target::from_json(t)?);
                    }
                }
                "workstation" => string(v, &mut c.workstation, "lectern")?,
                "wishlists" if !v.is_null() => {
                    for p in v.as_array().ok_or(())? {
                        // A wishlist with a null name or target list is dropped.
                        if p.is_null() || p.get("targets").is_some_and(Value::is_null) {
                            continue;
                        }
                        if p.get("name").is_some_and(Value::is_null) {
                            continue;
                        }
                        c.wishlists.push(Wishlist::from_json(p)?);
                    }
                }
                "foundSoundEnabled" => boolean(v, &mut c.found_sound_enabled)?,
                "foundToastEnabled" => boolean(v, &mut c.found_toast_enabled)?,
                "hudDetails" => boolean(v, &mut c.hud_details)?,
                "hudScale" => double(v, &mut c.hud_scale)?,
                "hudScaleX" => double(v, &mut c.hud_scale_x)?,
                "hudScaleY" => double(v, &mut c.hud_scale_y)?,
                "hudSnap" => boolean(v, &mut c.hud_snap)?,
                "lecternX" => int(v, &mut c.lectern_x)?,
                "lecternY" => int(v, &mut c.lectern_y)?,
                "lecternZ" => int(v, &mut c.lectern_z)?,
                "closeDelayTicks" => int(v, &mut c.close_delay_ticks)?,
                "retryDelayTicks" => int(v, &mut c.retry_delay_ticks)?,
                "hudEnabled" => boolean(v, &mut c.hud_enabled)?,
                "hudX" => double(v, &mut c.hud_x)?,
                "hudY" => double(v, &mut c.hud_y)?,
                _ => {}
            }
        }
        c.hud_scale = valid_scale(c.hud_scale);
        c.hud_scale_x = valid_scale(c.hud_scale_x);
        c.hud_scale_y = valid_scale(c.hud_scale_y);
        Ok(c)
    }

    pub fn load(host: &dyn ClientHost) -> Self {
        let Ok(path) = ConfigPath::new(CONFIG_FILE) else { return Self::default() };
        let files = host.config_files();
        match files.stat(&path) {
            Ok(None) => {
                let config = Self::default();
                config.save(host);
                config
            }
            Ok(Some(_)) => {
                let read = files.read(&path).map_err(|e| e.to_string()).and_then(|bytes| {
                    String::from_utf8(bytes.clone())
                        .ok()
                        .and_then(|text| Self::parse(&text).ok())
                        .ok_or_else(|| {
                            keep_broken(host, &bytes);
                            "it is not valid".to_owned()
                        })
                });
                match read {
                    Ok(config) => {
                        eprintln!("[Reroller] Config loaded.");
                        config
                    }
                    Err(e) => {
                        eprintln!("[Reroller] Failed to load config: {e}");
                        Self::default()
                    }
                }
            }
            Err(e) => {
                eprintln!("[Reroller] Failed to load config: {e}");
                Self::default()
            }
        }
    }

    pub fn save(&self, host: &dyn ClientHost) {
        let Ok(path) = ConfigPath::new(CONFIG_FILE) else { return };
        match host.config_files().write(&path, gson(self).as_bytes()) {
            Ok(()) => eprintln!("[Reroller] Config saved."),
            Err(e) => eprintln!("[Reroller] Failed to save config: {e}"),
        }
    }
}

/// Copies an unreadable config aside before defaults overwrite it. Earlier copies are kept.
fn keep_broken(host: &dyn ClientHost, bytes: &[u8]) {
    for i in 0..1000 {
        let name = if i == 0 { format!("{CONFIG_FILE}.broken") } else { format!("{CONFIG_FILE}.broken.{i}") };
        let Ok(path) = ConfigPath::new(&name) else { return };
        if matches!(host.config_files().stat(&path), Ok(None)) {
            match host.config_files().write(&path, bytes) {
                Ok(()) => eprintln!("[Reroller] Kept the unreadable config as {name}."),
                Err(e) => eprintln!("[Reroller] Failed to keep the unreadable config: {e}"),
            }
            return;
        }
    }
}

/// `GsonBuilder().setPrettyPrinting()`: two-space indent, and `< > & = '` escaped (they only occur
/// inside strings).
pub fn gson(value: &impl Serialize) -> String {
    let mut out = String::new();
    for c in serde_json::to_string_pretty(value).unwrap_or_default().chars() {
        match c {
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '=' => out.push_str("\\u003d"),
            '\'' => out.push_str("\\u0027"),
            c => out.push(c),
        }
    }
    out
}
