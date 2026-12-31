//! `ListOption` and `ListOptionEntry`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use mod_api::Text;

use super::{AnyOption, Binding, Controller, Event, Opt, OptionDescription, OptionFlag, StateManager};
use crate::controllers::{ListEntryWidget, Widget};
use crate::gfx::{Cx, Dim};

/// The parts of `ListOption<?>` the screen uses. Entries are known by their id.
pub trait AnyListOption: AnyOption {
    fn as_any_option(self: Rc<Self>) -> Rc<dyn AnyOption>;
    fn options(&self) -> Vec<Rc<dyn AnyListEntry>>;
    fn insert_new_entry(&self);
    fn remove_entry(&self, id: u64);
    /// `removeEntry` then `insertEntry(indexOf(entry) + by, entry)`; nothing past either end.
    fn move_entry(&self, id: u64, by: i32);
    fn index_of(&self, id: u64) -> Option<usize>;
    fn number_of_entries(&self) -> usize;
    fn minimum_number_of_entries(&self) -> usize;
    fn maximum_number_of_entries(&self) -> usize;
    fn collapsed(&self) -> bool;
    /// Better Clouds' `ListOptionDuck.forceExpanded`: the group can't be collapsed.
    fn force_expanded(&self) -> bool;
    /// Counts the changes that `addRefreshListener` tells of.
    fn refresh_version(&self) -> u64;
}

pub trait AnyListEntry: AnyOption {
    fn id(&self) -> u64;
    fn parent_group(&self) -> Rc<dyn AnyListOption>;
}

type Listener<T> = Rc<dyn Fn(&ListOption<T>, Event)>;

/// `ListOptionImpl`.
pub struct ListOption<T> {
    this: Weak<ListOption<T>>,
    name: Text,
    description: OptionDescription,
    state: StateManager<Vec<T>>,
    initial_value: Rc<dyn Fn() -> T>,
    controller: Rc<dyn Controller<T>>,
    entries: RefCell<Vec<Rc<ListOptionEntry<T>>>>,
    collapsed: Cell<bool>,
    force_expanded: Cell<bool>,
    available: Cell<bool>,
    minimum: usize,
    maximum: usize,
    insert_at_end: bool,
    flags: Vec<OptionFlag>,
    listeners: Vec<Listener<T>>,
    depth: Cell<u32>,
    refresh: Cell<u64>,
    next_id: Cell<u64>,
}

impl<T: Clone + PartialEq + 'static> ListOption<T> {
    pub fn create_builder() -> ListOptionBuilder<T> {
        ListOptionBuilder {
            name: Text::literal(""),
            description: OptionDescription::default(),
            controller: None,
            flags: Vec::new(),
            initial: None,
            collapsed: false,
            available: true,
            minimum: 0,
            maximum: i32::MAX as usize,
            insert_at_end: false,
            listeners: Vec::new(),
            state: None,
        }
    }
    pub fn pending_value(&self) -> Vec<T> {
        self.entries.borrow().iter().map(|e| e.value.borrow().clone()).collect()
    }
    pub fn request_set(&self, value: Vec<T>) {
        let entries = value.into_iter().map(|v| self.create_entry(v)).collect();
        *self.entries.borrow_mut() = entries;
        self.on_refresh();
    }
    pub fn set_collapsed(&self, collapsed: bool) {
        self.collapsed.set(collapsed);
    }
    pub fn set_force_expanded(&self, force: bool) {
        self.force_expanded.set(force);
    }
    fn create_entry(&self, value: T) -> Rc<ListOptionEntry<T>> {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        Rc::new_cyclic(|this| ListOptionEntry { this: this.clone(), id, group: self.this.clone(), value: RefCell::new(value) })
    }
    fn trigger_listener(&self, event: Event, allow_depth: bool) {
        if allow_depth || self.depth.get() == 0 {
            assert!(self.depth.get() <= 10, "Listener depth exceeded 10! Possible cyclic listener pattern");
            self.depth.set(self.depth.get() + 1);
            for listener in &self.listeners {
                listener(self, event);
            }
            self.depth.set(self.depth.get() - 1);
        }
    }
    fn on_refresh(&self) {
        self.refresh.set(self.refresh.get() + 1);
        self.trigger_listener(Event::Other, true);
    }
}

impl<T: Clone + PartialEq + 'static> AnyOption for ListOption<T> {
    fn name(&self) -> Text {
        self.name.clone()
    }
    fn description(&self) -> OptionDescription {
        self.description.clone()
    }
    fn available(&self) -> bool {
        self.available.get()
    }
    fn set_available(&self, available: bool) {
        if self.available.replace(available) != available {
            if !available && self.state.sync() {
                self.trigger_listener(Event::StateChange, false);
            }
            self.trigger_listener(Event::AvailabilityChange, !available);
        }
    }
    fn changed(&self) -> bool {
        self.state.binding.get_value() != self.pending_value()
    }
    fn apply_value(&self) -> bool {
        if self.changed() {
            self.state.binding.set_value(self.pending_value());
            return true;
        }
        false
    }
    fn forget_pending_value(&self) {
        self.request_set(self.state.binding.get_value());
    }
    fn request_set_default(&self) {
        self.request_set(self.state.binding.default.clone());
    }
    fn is_pending_value_default(&self) -> bool {
        self.state.binding.default == self.pending_value()
    }
    fn flags(&self) -> Vec<OptionFlag> {
        self.flags.clone()
    }
    fn provide_widget(&self, _cx: &Cx, _dim: Dim) -> Box<dyn Widget> {
        unreachable!("a list option is a group; its entries have the widgets")
    }
}

impl<T: Clone + PartialEq + 'static> AnyListOption for ListOption<T> {
    fn as_any_option(self: Rc<Self>) -> Rc<dyn AnyOption> {
        self
    }
    fn options(&self) -> Vec<Rc<dyn AnyListEntry>> {
        self.entries.borrow().iter().map(|e| e.clone() as Rc<dyn AnyListEntry>).collect()
    }
    fn insert_new_entry(&self) {
        let entry = self.create_entry((self.initial_value)());
        let at = if self.insert_at_end { self.entries.borrow().len() } else { 0 };
        self.entries.borrow_mut().insert(at, entry);
        self.on_refresh();
    }
    fn remove_entry(&self, id: u64) {
        if let Some(i) = self.index_of(id) {
            self.entries.borrow_mut().remove(i);
            self.on_refresh();
        }
    }
    fn move_entry(&self, id: u64, by: i32) {
        let Some(from) = self.index_of(id) else { return };
        let to = from as i32 + by;
        if to < 0 || to >= self.number_of_entries() as i32 {
            return;
        }
        let entry = self.entries.borrow_mut().remove(from);
        self.on_refresh();
        self.entries.borrow_mut().insert(to as usize, entry);
        self.on_refresh();
    }
    fn index_of(&self, id: u64) -> Option<usize> {
        self.entries.borrow().iter().position(|e| e.id == id)
    }
    fn number_of_entries(&self) -> usize {
        self.entries.borrow().len()
    }
    fn minimum_number_of_entries(&self) -> usize {
        self.minimum
    }
    fn maximum_number_of_entries(&self) -> usize {
        self.maximum
    }
    fn collapsed(&self) -> bool {
        self.collapsed.get()
    }
    fn force_expanded(&self) -> bool {
        self.force_expanded.get()
    }
    fn refresh_version(&self) -> u64 {
        self.refresh.get()
    }
}

/// `ListOptionEntryImpl`.
pub struct ListOptionEntry<T> {
    this: Weak<ListOptionEntry<T>>,
    id: u64,
    group: Weak<ListOption<T>>,
    value: RefCell<T>,
}

impl<T> ListOptionEntry<T> {
    fn group(&self) -> Rc<ListOption<T>> {
        self.group.upgrade().expect("a list entry's list is alive")
    }
}

impl<T: Clone + PartialEq + 'static> AnyOption for ListOptionEntry<T> {
    fn name(&self) -> Text {
        self.group().name.clone()
    }
    fn description(&self) -> OptionDescription {
        self.group().description.clone()
    }
    fn available(&self) -> bool {
        self.group().available.get()
    }
    fn set_available(&self, _available: bool) {}
    fn changed(&self) -> bool {
        false
    }
    fn apply_value(&self) -> bool {
        false
    }
    fn forget_pending_value(&self) {}
    fn request_set_default(&self) {}
    fn is_pending_value_default(&self) -> bool {
        false
    }
    fn can_reset_to_default(&self) -> bool {
        false
    }
    /// `EntryController.provideWidget`: the controller sees the entry without its name.
    fn provide_widget(&self, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        let entry = self.this.upgrade().expect("entry is alive");
        let inner = self.group().controller.clone().provide_widget(Rc::new(HiddenNameListOptionEntry(entry.clone())), cx, dim);
        Box::new(ListEntryWidget::new(cx, entry, inner))
    }
}

impl<T: Clone + PartialEq + 'static> AnyListEntry for ListOptionEntry<T> {
    fn id(&self) -> u64 {
        self.id
    }
    fn parent_group(&self) -> Rc<dyn AnyListOption> {
        self.group()
    }
}

/// `HiddenNameListOptionEntry`.
struct HiddenNameListOptionEntry<T>(Rc<ListOptionEntry<T>>);

impl<T: Clone + PartialEq + 'static> AnyOption for HiddenNameListOptionEntry<T> {
    fn name(&self) -> Text {
        Text::literal("")
    }
    fn description(&self) -> OptionDescription {
        self.0.description()
    }
    fn available(&self) -> bool {
        self.0.available()
    }
    fn set_available(&self, _available: bool) {}
    fn changed(&self) -> bool {
        false
    }
    fn apply_value(&self) -> bool {
        false
    }
    fn forget_pending_value(&self) {}
    fn request_set_default(&self) {}
    fn is_pending_value_default(&self) -> bool {
        false
    }
    fn can_reset_to_default(&self) -> bool {
        false
    }
    fn provide_widget(&self, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        self.0.provide_widget(cx, dim)
    }
}

impl<T: Clone + PartialEq + 'static> Opt<T> for HiddenNameListOptionEntry<T> {
    fn pending_value(&self) -> T {
        self.0.value.borrow().clone()
    }
    fn request_set(&self, value: T) {
        *self.0.value.borrow_mut() = value;
        // An entry already taken out of its list tells nobody, though Java would.
        if let Some(group) = self.0.group.upgrade() {
            group.trigger_listener(Event::Other, true);
        }
    }
}

/// `ListOption.Builder`.
pub struct ListOptionBuilder<T> {
    name: Text,
    description: OptionDescription,
    controller: Option<Rc<dyn Controller<T>>>,
    flags: Vec<OptionFlag>,
    initial: Option<Rc<dyn Fn() -> T>>,
    collapsed: bool,
    available: bool,
    minimum: usize,
    maximum: usize,
    insert_at_end: bool,
    listeners: Vec<Listener<T>>,
    state: Option<StateManager<Vec<T>>>,
}

impl<T: Clone + PartialEq + 'static> ListOptionBuilder<T> {
    pub fn name(mut self, name: Text) -> Self {
        self.name = name;
        self
    }
    pub fn description(mut self, description: OptionDescription) -> Self {
        self.description = description;
        self
    }
    pub fn initial(self, value: T) -> Self {
        self.initial_supplier(move || value.clone())
    }
    pub fn initial_supplier(mut self, f: impl Fn() -> T + 'static) -> Self {
        self.initial = Some(Rc::new(f));
        self
    }
    pub fn controller(mut self, controller: impl Controller<T> + 'static) -> Self {
        self.controller = Some(Rc::new(controller));
        self
    }
    pub fn state(mut self, state: StateManager<Vec<T>>) -> Self {
        self.state = Some(state);
        self
    }
    pub fn binding(self, default: Vec<T>, get: impl Fn() -> Vec<T> + 'static, set: impl Fn(Vec<T>) + 'static) -> Self {
        self.state(StateManager::create_simple(Binding::generic(default, get, set)))
    }
    pub fn available(mut self, available: bool) -> Self {
        self.available = available;
        self
    }
    pub fn minimum_number_of_entries(mut self, n: usize) -> Self {
        self.minimum = n;
        self
    }
    pub fn maximum_number_of_entries(mut self, n: usize) -> Self {
        self.maximum = n;
        self
    }
    pub fn insert_entries_at_end(mut self, at_end: bool) -> Self {
        self.insert_at_end = at_end;
        self
    }
    pub fn flag(mut self, flag: OptionFlag) -> Self {
        self.flags.push(flag);
        self
    }
    pub fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }
    pub fn listener(mut self, f: impl Fn(&ListOption<T>, Vec<T>) + 'static) -> Self {
        self.listeners.push(Rc::new(move |o, _| f(o, o.pending_value())));
        self
    }
    pub fn build(self) -> Rc<ListOption<T>> {
        let state = self.state.expect("either a state manager or binding must be set");
        let initial_value = self.initial.expect("`initialValue` must not be null");
        let controller = self.controller.expect("`controller` must not be null");
        let values = state.binding.get_value();
        let list = Rc::new_cyclic(|this| ListOption {
            this: this.clone(),
            name: self.name,
            description: self.description,
            state,
            initial_value,
            controller,
            entries: RefCell::default(),
            collapsed: Cell::new(self.collapsed),
            force_expanded: Cell::new(false),
            available: Cell::new(self.available),
            minimum: self.minimum,
            maximum: self.maximum,
            insert_at_end: self.insert_at_end,
            flags: self.flags,
            listeners: self.listeners,
            depth: Cell::new(0),
            refresh: Cell::new(0),
            next_id: Cell::new(0),
        });
        let entries = values.into_iter().map(|v| list.create_entry(v)).collect();
        *list.entries.borrow_mut() = entries;
        list.trigger_listener(Event::Initial, false);
        list
    }
}
