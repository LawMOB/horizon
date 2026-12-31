//! What the Java option classes promise their screens. YACL has no unit tests of its own.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use mod_api::Text;

use super::*;
use crate::controllers::{StringController, TickBoxController};

fn tick(value: Rc<Cell<bool>>) -> OptionBuilder<bool> {
    let set = value.clone();
    YaclOption::create_builder().binding(true, move || value.get(), move |v| set.set(v)).controller(TickBoxController)
}

#[test]
fn a_simple_option_waits_for_apply() {
    let value = Rc::new(Cell::new(false));
    let o = tick(value.clone()).build();
    o.request_set(true);
    assert!(o.changed() && !value.get());
    assert!(o.apply_value() && value.get() && !o.changed());
    o.request_set(false);
    o.forget_pending_value();
    assert!(o.pending_value() && !o.changed());
}

#[test]
fn an_instant_option_writes_and_goes_back() {
    let value = Rc::new(Cell::new(false));
    let o = tick(value.clone()).instant(true).build();
    o.request_set(true);
    assert!(value.get() && o.changed());
    o.forget_pending_value();
    assert!(!value.get() && !o.changed());
}

#[test]
fn an_unavailable_option_drops_its_change() {
    let o = tick(Rc::default()).build();
    o.request_set(true);
    o.set_available(false);
    assert!(!o.pending_value() && !o.available());
}

#[test]
fn listeners_hear_each_event_once() {
    let events = Rc::new(RefCell::new(Vec::new()));
    let heard = events.clone();
    let o = tick(Rc::default()).add_listener(move |_, e| heard.borrow_mut().push(e)).build();
    o.request_set(true);
    o.request_set(true);
    o.set_available(false);
    assert_eq!(*events.borrow(), [Event::Initial, Event::StateChange, Event::StateChange, Event::AvailabilityChange]);
}

#[test]
fn an_appended_description_keeps_the_first() {
    let o = tick(Rc::default()).description(OptionDescription::of([Text::literal("a")])).build();
    o.append_to_description(OptionDescription::of([Text::literal("b")]));
    o.append_to_description(OptionDescription::of([Text::literal("c")]));
    fn plain(t: &Text) -> String {
        let mod_api::text::TextContent::Literal(mut s) = t.content.clone() else { panic!() };
        for child in &t.children { s.push_str(&plain(child)); }
        s
    }
    assert_eq!(plain(&o.description().text), "a\nc");
}

#[test]
fn a_list_inserts_moves_and_removes() {
    let value = Rc::new(RefCell::new(vec!["a".to_owned(), "b".to_owned()]));
    let (get, set) = (value.clone(), value.clone());
    let list = ListOption::create_builder()
        .binding(vec![], move || get.borrow().clone(), move |v| *set.borrow_mut() = v)
        .initial("new".to_owned())
        .controller(StringController)
        .build();
    assert!(!list.changed());
    list.insert_new_entry();
    assert_eq!(list.pending_value(), ["new", "a", "b"]);
    let id = list.options()[0].id();
    list.move_entry(id, 1);
    list.move_entry(id, 5);
    assert_eq!(list.pending_value(), ["a", "new", "b"]);
    list.remove_entry(id);
    assert!(!list.changed());
    list.request_set_default();
    assert!(list.apply_value() && value.borrow().is_empty());
}

#[test]
fn the_library_config_reads_and_writes_json5() {
    let c = yacl_config::YaclConfig { show_color_picker_indicator: false, preload_complex_image_formats: true };
    assert_eq!(yacl_config::parse(&yacl_config::write(c)), c);
    assert!(yacl_config::parse("").show_color_picker_indicator);
}
