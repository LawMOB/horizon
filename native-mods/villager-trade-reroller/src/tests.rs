//! `RegressionTests` and `ConvenienceTests`. `ConfigFilesTest` covers Java's own temp-file replace,
//! which the host does here.

use crate::access::OfferInfo;
use crate::config::{self, Kind, Status, Target};
use crate::controller::SessionStats;
use crate::trade::matches;

fn offer(result: &str, payment: &str, price: i32, second: &str, second_price: i32) -> OfferInfo {
    OfferInfo {
        result: result.into(),
        count: 1,
        payment: payment.into(),
        price,
        second: second.into(),
        second_price,
        enchantments: Vec::new(),
        out_of_stock: false,
    }
}

fn book(price: i32, level: i32) -> OfferInfo {
    OfferInfo {
        enchantments: vec![("minecraft:thorns".into(), level)],
        ..offer("minecraft:enchanted_book", "minecraft:emerald", price, "minecraft:book", 1)
    }
}

#[test]
fn regression_checks() {
    let json = serde_json::from_str(r#"{"enchantmentId":"minecraft:thorns","minLevel":3,"maxEmeraldCost":21}"#).unwrap();
    let mut t = Target::from_json(&json).unwrap();
    assert!(t.active() && t.kind == Kind::Enchantment, "legacy defaults");
    assert!(matches(&t, &book(21, 3)), "inclusive price and level boundaries");
    assert!(!matches(&t, &book(22, 3)), "over budget");
    assert!(!matches(&t, &book(10, 2)), "under level");
    t.record(21, 1, 3, 1, "thorns III");
    assert!(!matches(&t, &book(15, 3)), "found requires explicit continue");
    t.status = Status::Active;
    assert!(!matches(&t, &book(21, 3)), "equal price must not notify again");
    assert!(matches(&t, &book(15, 3)), "improved price notifies");
    t.record(15, 1, 3, 1, "better");
    t.status = Status::Active;
    assert!(!matches(&t, &book(18, 3)), "worse price ignored");
    assert!(matches(&t, &book(11, 3)), "second improvement notifies");
    t.status = Status::Acquired;
    assert!(!matches(&t, &book(1, 3)), "acquired suppressed");
    t.status = Status::Ignored;
    assert!(!matches(&t, &book(1, 3)), "ignored suppressed");
    t.reset();
    assert!(t.active() && t.best_price == -1 && t.enchantment_id == "minecraft:thorns" && t.max_emerald_cost == 21);
    t.kind = Kind::Item;
    t.item_id = "minecraft:emerald".into();
    t.payment_item_id = "minecraft:wheat".into();
    t.max_emerald_cost = 20;
    let wheat = offer("minecraft:emerald", "minecraft:wheat", 20, "", 0);
    assert!(matches(&t, &wheat), "villager buying wheat");
    t.min_quantity = 2;
    assert!(!matches(&t, &wheat), "quantity filter");
    t.min_quantity = 1;
    assert!(!matches(&t, &offer("minecraft:emerald", "minecraft:carrot", 20, "", 0)), "payment type matters");
    let second = offer("minecraft:emerald", "minecraft:wheat", 20, "minecraft:book", 2);
    assert!(!matches(&t, &second), "unexpected second cost rejected");
    t.second_payment_item_id = "minecraft:book".into();
    t.max_second_payment = 2;
    assert!(matches(&t, &second), "explicit second cost accepted");
    t.max_second_payment = 1;
    assert!(!matches(&t, &second), "second cost cap");
    t.record(20, 1, 0, 0, "saved");
    t.status = Status::Active;
    assert!(t.better(20, 2, 0, 0), "better unit price");
    assert!(!t.better(10, 1, 0, 1), "secondary cost increase isn't improvement");
    let copy = Target::from_json(&serde_json::from_str(&config::gson(&t)).unwrap()).unwrap();
    assert!(copy.best_price == 20 && copy.status == Status::Active && copy.payment_item_id == "minecraft:wheat");

    let mut stats = SessionStats::default();
    for _ in 0..60 {
        stats.tick();
    }
    stats.attempt();
    stats.attempt();
    assert!(stats.attempts == 2 && stats.seconds() == 3, "session stats before interruption");
    stats.tick();
    stats.attempt();
    assert!(stats.attempts == 3 && stats.seconds() == 3, "resume preserves stats");
    stats.reset();
    assert!(stats.attempts == 0 && stats.seconds() == 0, "explicit new session resets");
}

#[test]
fn wishlist_round_trip_excludes_results_and_does_not_share_targets() {
    let mut t = Target::book("minecraft:mending", 1, 15);
    t.record(12, 1, 1, 1, "saved");
    let p = config::capture("My books", "lectern", std::slice::from_ref(&t)).unwrap();
    let json = config::export(&p).unwrap();
    let mut copy = config::parse(&json).unwrap();
    assert_eq!("My books", copy.name);
    assert_eq!(15, copy.targets[0].max_emerald_cost);
    assert_eq!(-1, copy.targets[0].best_price);
    assert!(copy.targets[0].active());
    copy.targets[0].max_emerald_cost = 1;
    assert_eq!(15, t.max_emerald_cost);
    assert!(!json.contains("saved"));
}

#[test]
fn imported_item_keeps_both_payments() {
    let t = Target {
        kind: Kind::Item,
        item_id: "minecraft:flint".into(),
        payment_item_id: "minecraft:gravel".into(),
        second_payment_item_id: "minecraft:emerald".into(),
        max_second_payment: 1,
        min_quantity: 10,
        ..Target::default()
    };
    let p = config::capture("Flint", "fletching_table", &[t]).unwrap();
    let p = config::parse(&config::export(&p).unwrap()).unwrap();
    assert_eq!("minecraft:gravel", p.targets[0].payment_item_id);
    assert_eq!(10, p.targets[0].min_quantity);
    assert_eq!(1, p.targets[0].max_second_payment);
}

#[test]
fn invalid_imports_are_rejected() {
    let long = " ".repeat(65537);
    for invalid in ["null", "{broken", "{}", "{\"format\":2}", &long, "{\"name\":\"Bad\",\"targets\":[null]}"] {
        assert!(config::parse(invalid).is_err(), "accepted invalid wishlist {invalid:.40}");
    }
}

#[test]
fn compare_with_previous_best() {
    let mut t = Target::default();
    t.record(21, 1, 3, 1, "first");
    t.record(11, 1, 3, 1, "second");
    assert_eq!(21, t.previous_best_price);
    assert_eq!(11, t.best_price);
    t.reset();
    assert_eq!(-1, t.previous_best_price);
}

#[test]
fn starter_presets_are_independent() {
    let mut p = config::starters();
    assert_eq!(3, p.len());
    p[0].targets.clear();
    assert!(!config::starters()[0].targets.is_empty());
}
