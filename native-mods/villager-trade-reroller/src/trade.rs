//! `TradeMatcher` and `TradeUtil`.

use mod_api::ClientHost;

use crate::access::{Enchantment, OfferInfo};
use crate::config::{Config, Kind, Target};
use crate::names;

pub fn matches(target: &Target, offer: &OfferInfo) -> bool {
    if !target.active() || offer.price > target.max_emerald_cost {
        return false;
    }
    let mut level = 0;
    if target.kind == Kind::Enchantment {
        level = level_of(offer, &target.enchantment_id);
        if offer.result != "minecraft:enchanted_book" || offer.payment != "minecraft:emerald" || level < target.min_level {
            return false;
        }
        if offer.second_price > 0 && offer.second != "minecraft:book" {
            return false;
        }
    } else {
        if offer.result != target.item_id || offer.payment != target.payment_item_id || offer.count < target.min_quantity {
            return false;
        }
        if target.second_payment_item_id.trim().is_empty() {
            if offer.second_price != 0 {
                return false;
            }
        } else if offer.second != target.second_payment_item_id || offer.second_price > target.max_second_payment {
            return false;
        }
    }
    target.better(offer.price, offer.count, level, offer.second_price)
}

fn level_of(offer: &OfferInfo, id: &str) -> i32 {
    offer.enchantments.iter().find(|(e, _)| e == id).map_or(0, |(_, l)| *l)
}

pub struct Match {
    /// Index into `Config::targets`.
    pub target: usize,
    pub offer: usize,
    pub description: String,
}

pub struct TradeResult {
    pub matches: Vec<Match>,
    pub last_offer_seen: String,
}

pub fn check_trades(host: &dyn ClientHost, config: &Config, offers: &[OfferInfo]) -> TradeResult {
    let seen: Vec<(usize, &OfferInfo)> = offers.iter().enumerate().filter(|(_, o)| !o.out_of_stock).collect();
    let mut found = Vec::new();
    for (index, target) in config.targets.iter().enumerate() {
        if !target.applies_to(&config.workstation) {
            continue;
        }
        let mut best: Option<(usize, &OfferInfo)> = None;
        for (at, offer) in seen.iter().copied() {
            if matches(target, offer)
                && best.is_none_or(|(_, b)| {
                    i64::from(offer.price) * i64::from(b.count) < i64::from(b.price) * i64::from(offer.count)
                })
            {
                best = Some((at, offer));
            }
        }
        if let Some((at, offer)) = best {
            found.push(Match { target: index, offer: at, description: describe(host, offer, Some(target)) });
        }
    }
    let last_offer_seen = seen
        .last()
        .map_or_else(|| names::tr(host, "trade.no_trades", &[]), |(_, o)| describe(host, o, None));
    TradeResult { matches: found, last_offer_seen }
}

/// Reference floor for vanilla book trades; server datapacks and discounts may change actual prices.
pub fn vanilla_base_minimum(target: &Target, enchantments: &[Enchantment]) -> i32 {
    let Some(id) = names::identifier(&target.enchantment_id) else { return -1 };
    if target.kind != Kind::Enchantment || !id.starts_with("minecraft:") {
        return -1;
    }
    let Some(e) = enchantments.iter().find(|e| e.id == id) else { return -1 };
    let multiplier = if e.double_price { 2 } else { 1 };
    ((2 + 3 * target.best_level) * multiplier).min(64)
}

pub fn level_in(offer: &OfferInfo, target: &Target) -> i32 {
    level_of(offer, &target.enchantment_id)
}

fn describe(host: &dyn ClientHost, offer: &OfferInfo, target: Option<&Target>) -> String {
    let mut result = names::name(host, &offer.result, false);
    match target {
        Some(t) if t.kind == Kind::Enchantment => {
            result = format!("{} {}", names::name(host, &t.enchantment_id, true), level_of(offer, &t.enchantment_id));
        }
        _ if !offer.enchantments.is_empty() => {
            // `Map.toString`.
            let map: Vec<String> = offer.enchantments.iter().map(|(e, l)| format!("{e}={l}")).collect();
            result.push_str(&format!(" {{{}}}", map.join(", ")));
        }
        _ => {}
    }
    let second = if offer.second_price == 0 {
        String::new()
    } else {
        format!(" + {} {}", offer.second_price, names::name(host, &offer.second, false))
    };
    names::tr(
        host,
        "trade.item_description",
        &[
            &offer.count.to_string(),
            &result,
            &offer.price.to_string(),
            &names::name(host, &offer.payment, false),
            &second,
        ],
    )
}
