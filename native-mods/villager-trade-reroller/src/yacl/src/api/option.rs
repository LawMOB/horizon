//! `Option`, `ButtonOption`, `LabelOption` and `Controller`.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

use mod_api::Text;

use super::{Binding, OptionDescription, OptionFlag, StateManager};
use crate::controllers::{ActionController, LabelController, Widget};
use crate::gfx::{Cx, Dim, colored};

/// The parts of `Option<?>` that need no value type.
pub trait AnyOption {
    fn name(&self) -> Text;
    fn description(&self) -> OptionDescription;
    fn available(&self) -> bool;
    fn set_available(&self, available: bool);
    /// Whether the pending value differs from the bound one.
    fn changed(&self) -> bool;
    fn apply_value(&self) -> bool;
    fn forget_pending_value(&self);
    fn request_set_default(&self);
    fn is_pending_value_default(&self) -> bool;
    fn can_reset_to_default(&self) -> bool {
        true
    }
    fn flags(&self) -> Vec<OptionFlag> {
        Vec::new()
    }
    /// Counts the state changes, for widgets that keep something made from the value
    /// (`OptionEventListener.Event.STATE_CHANGE`).
    fn state_version(&self) -> u64 {
        0
    }
    /// `controller().provideWidget(screen, dimension)`.
    fn provide_widget(&self, cx: &Cx, dim: Dim) -> Box<dyn Widget>;
}

/// `Option<T>` as a controller sees it.
pub trait Opt<T>: AnyOption {
    fn pending_value(&self) -> T;
    fn request_set(&self, value: T);
}

/// `Controller<T>`.
pub trait Controller<T> {
    fn format(&self, option: &dyn Opt<T>) -> Text;
    fn provide_widget(self: Rc<Self>, option: Rc<dyn Opt<T>>, cx: &Cx, dim: Dim) -> Box<dyn Widget>;
}

/// `OptionEventListener.Event`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Initial,
    StateChange,
    AvailabilityChange,
    Other,
}

type Listener<T> = Rc<dyn Fn(&YaclOption<T>, Event)>;

/// `OptionImpl`.
pub struct YaclOption<T> {
    this: Weak<YaclOption<T>>,
    name: Text,
    description: RefCell<OptionDescription>,
    original_description: RefCell<Option<OptionDescription>>,
    description_function: Rc<dyn Fn(T) -> OptionDescription>,
    controller: Rc<dyn Controller<T>>,
    available: Cell<bool>,
    flags: Vec<OptionFlag>,
    state: StateManager<T>,
    listeners: RefCell<Vec<Listener<T>>>,
    depth: Cell<u32>,
    version: Cell<u64>,
}

impl<T: Clone + PartialEq + 'static> YaclOption<T> {
    pub fn create_builder() -> OptionBuilder<T> {
        OptionBuilder {
            name: colored(Text::literal("Name not specified!"), "red"),
            description: Rc::new(|_| OptionDescription::default()),
            controller: None,
            available: true,
            flags: Vec::new(),
            listeners: Vec::new(),
            binding: None,
            instant: false,
            state: None,
        }
    }
    pub fn pending_value(&self) -> T {
        self.state.get()
    }
    pub fn request_set(&self, value: T) {
        let changed = self.state.set(value);
        self.state_changed(changed);
    }
    pub fn controller(&self) -> &Rc<dyn Controller<T>> {
        &self.controller
    }
    pub fn add_event_listener(&self, f: impl Fn(&YaclOption<T>, Event) + 'static) {
        self.listeners.borrow_mut().push(Rc::new(f));
    }
    /// Sets the description until the next event sets it from the builder's again.
    pub fn set_description(&self, description: OptionDescription) {
        *self.original_description.borrow_mut() = Some(description.clone());
        *self.description.borrow_mut() = description;
    }
    /// Adds a line under the description that [`Self::set_description`] or the builder gave.
    pub fn append_to_description(&self, description: OptionDescription) {
        let original = self.original_description.borrow_mut().get_or_insert_with(|| self.description.borrow().clone()).text.clone();
        *self.description.borrow_mut() = OptionDescription::of([original, description.text]);
    }
    /// The option as the screen's groups hold it.
    pub fn any(&self) -> Rc<dyn AnyOption> {
        self.this.upgrade().expect("option is alive")
    }
    fn state_changed(&self, changed: bool) {
        if changed {
            self.version.set(self.version.get() + 1);
            self.trigger_listener(Event::StateChange, false);
        }
    }
    fn trigger_listener(&self, event: Event, allow_depth: bool) {
        if allow_depth || self.depth.get() == 0 {
            assert!(
                self.depth.get() <= 10,
                "Listener depth exceeded 10! Possible cyclic listener pattern: a listener triggered an event that triggered the initial event etc etc."
            );
            self.depth.set(self.depth.get() + 1);
            let listeners = self.listeners.borrow().clone();
            for listener in listeners {
                listener(self, event);
            }
            // The Java constructor adds this as the last of the builder's listeners.
            *self.description.borrow_mut() = (self.description_function)(self.pending_value());
            self.depth.set(self.depth.get() - 1);
        }
    }
}

impl<T: Clone + PartialEq + 'static> AnyOption for YaclOption<T> {
    fn name(&self) -> Text {
        self.name.clone()
    }
    fn description(&self) -> OptionDescription {
        self.description.borrow().clone()
    }
    fn available(&self) -> bool {
        self.available.get()
    }
    fn set_available(&self, available: bool) {
        if self.available.replace(available) != available {
            if !available {
                let changed = self.state.sync();
                self.state_changed(changed);
            }
            self.trigger_listener(Event::AvailabilityChange, !available);
        }
    }
    fn changed(&self) -> bool {
        !self.state.is_synced()
    }
    fn apply_value(&self) -> bool {
        if self.changed() {
            self.state.apply();
            return true;
        }
        false
    }
    fn forget_pending_value(&self) {
        let changed = self.state.sync();
        self.state_changed(changed);
    }
    fn request_set_default(&self) {
        let changed = self.state.reset_to_default();
        self.state_changed(changed);
    }
    fn is_pending_value_default(&self) -> bool {
        self.state.is_default()
    }
    fn flags(&self) -> Vec<OptionFlag> {
        self.flags.clone()
    }
    fn state_version(&self) -> u64 {
        self.version.get()
    }
    fn provide_widget(&self, cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        self.controller.clone().provide_widget(self.this.upgrade().expect("option is alive"), cx, dim)
    }
}

impl<T: Clone + PartialEq + 'static> Opt<T> for YaclOption<T> {
    fn pending_value(&self) -> T {
        self.state.get()
    }
    fn request_set(&self, value: T) {
        YaclOption::request_set(self, value);
    }
}

/// `Option.Builder`.
pub struct OptionBuilder<T> {
    name: Text,
    description: Rc<dyn Fn(T) -> OptionDescription>,
    controller: Option<Rc<dyn Controller<T>>>,
    available: bool,
    flags: Vec<OptionFlag>,
    listeners: Vec<Listener<T>>,
    binding: Option<Binding<T>>,
    instant: bool,
    state: Option<StateManager<T>>,
}

impl<T: Clone + PartialEq + 'static> OptionBuilder<T> {
    pub fn name(mut self, name: Text) -> Self {
        self.name = name;
        self
    }
    pub fn description(self, description: OptionDescription) -> Self {
        self.description_function(move |_| description.clone())
    }
    /// `description(Function<T, OptionDescription>)`.
    pub fn description_function(mut self, f: impl Fn(T) -> OptionDescription + 'static) -> Self {
        self.description = Rc::new(f);
        self
    }
    pub fn controller(mut self, controller: impl Controller<T> + 'static) -> Self {
        self.controller = Some(Rc::new(controller));
        self
    }
    pub fn controller_rc(mut self, controller: Rc<dyn Controller<T>>) -> Self {
        self.controller = Some(controller);
        self
    }
    pub fn state_manager(mut self, state: StateManager<T>) -> Self {
        self.state = Some(state);
        self
    }
    pub fn binding(mut self, default: T, get: impl Fn() -> T + 'static, set: impl Fn(T) + 'static) -> Self {
        self.binding = Some(Binding::generic(default, get, set));
        self
    }
    pub fn available(mut self, available: bool) -> Self {
        self.available = available;
        self
    }
    pub fn flag(mut self, flag: OptionFlag) -> Self {
        self.flags.push(flag);
        self
    }
    pub fn instant(mut self, instant: bool) -> Self {
        self.instant = instant;
        self
    }
    pub fn add_listener(mut self, f: impl Fn(&YaclOption<T>, Event) + 'static) -> Self {
        self.listeners.push(Rc::new(f));
        self
    }
    /// `listener(BiConsumer<Option<T>, T>)`: every event, with the pending value.
    pub fn listener(self, f: impl Fn(&YaclOption<T>, T) + 'static) -> Self {
        self.add_listener(move |o, _| f(o, o.pending_value()))
    }
    pub fn build(self) -> Rc<YaclOption<T>> {
        let state = match (self.binding, self.instant) {
            (Some(b), true) => StateManager::create_instant(b),
            (Some(b), false) => StateManager::create_simple(b),
            (None, _) => self.state.expect("`stateManager` must not be null when building `Option`"),
        };
        let controller = self.controller.expect("`control` must not be null when building `Option`");
        let option = Rc::new_cyclic(|this| YaclOption {
            this: this.clone(),
            name: self.name,
            description: RefCell::default(),
            original_description: RefCell::new(None),
            description_function: self.description,
            controller,
            available: Cell::new(self.available),
            flags: self.flags,
            state,
            listeners: RefCell::new(self.listeners),
            depth: Cell::new(0),
            version: Cell::new(0),
        });
        option.trigger_listener(Event::Initial, false);
        option
    }
}

/// `LabelOption`: a `Component` option with a [`LabelController`].
pub struct LabelOption;

impl LabelOption {
    pub fn create(label: Text) -> Rc<YaclOption<Text>> {
        Self::with_state(StateManager::create_immutable(label))
    }
    /// `LabelOption.createBuilder().state(...)`.
    pub fn with_state(state: StateManager<Text>) -> Rc<YaclOption<Text>> {
        YaclOption::create_builder().name(Text::literal("Label Option")).state_manager(state).controller(LabelController).build()
    }
}

/// `ButtonOption`. A `name` closure is what Better Clouds' `CustomButtonOption` adds.
pub struct ButtonOption {
    this: Weak<ButtonOption>,
    name: Rc<dyn Fn() -> Text>,
    description: OptionDescription,
    available: Cell<bool>,
    action: Rc<dyn Fn(&Cx, &ButtonOption)>,
    controller: ActionController,
}

impl ButtonOption {
    pub fn create_builder() -> ButtonOptionBuilder {
        ButtonOptionBuilder {
            name: Rc::new(|| Text::literal("")),
            description: OptionDescription::default(),
            text: Text::translate("yacl.control.action.execute", vec![]),
            available: true,
            centered: false,
            silent: false,
            action: Rc::new(|_, _| {}),
        }
    }
    pub fn execute(&self, cx: &Cx) {
        (self.action.clone())(cx, self);
    }
    pub fn any(&self) -> Rc<dyn AnyOption> {
        self.this.upgrade().expect("option is alive")
    }
}

impl AnyOption for ButtonOption {
    fn name(&self) -> Text {
        (self.name)()
    }
    fn description(&self) -> OptionDescription {
        self.description.clone()
    }
    fn available(&self) -> bool {
        self.available.get()
    }
    fn set_available(&self, available: bool) {
        self.available.set(available);
    }
    fn changed(&self) -> bool {
        false
    }
    fn apply_value(&self) -> bool {
        false
    }
    fn forget_pending_value(&self) {}
    fn request_set_default(&self) {}
    fn is_pending_value_default(&self) -> bool {
        true
    }
    fn provide_widget(&self, _cx: &Cx, dim: Dim) -> Box<dyn Widget> {
        self.controller.provide(self.this.upgrade().expect("option is alive"), dim)
    }
}

pub struct ButtonOptionBuilder {
    name: Rc<dyn Fn() -> Text>,
    description: OptionDescription,
    text: Text,
    available: bool,
    centered: bool,
    silent: bool,
    action: Rc<dyn Fn(&Cx, &ButtonOption)>,
}

impl ButtonOptionBuilder {
    pub fn name(self, name: Text) -> Self {
        self.name_supplier(move || name.clone())
    }
    /// `CustomButtonOption.Builder.name(Supplier<Component>)`.
    pub fn name_supplier(mut self, name: impl Fn() -> Text + 'static) -> Self {
        self.name = Rc::new(name);
        self
    }
    pub fn description(mut self, description: OptionDescription) -> Self {
        self.description = description;
        self
    }
    /// The text at the right (`EXECUTE`).
    pub fn text(mut self, text: Text) -> Self {
        self.text = text;
        self
    }
    /// Draws the name in the middle and no text, as `CustomActionController` does.
    pub fn silent(mut self) -> Self {
        self.silent = true;
        self
    }
    pub fn centered(mut self) -> Self {
        self.centered = true;
        self
    }
    pub fn available(mut self, available: bool) -> Self {
        self.available = available;
        self
    }
    pub fn action(mut self, action: impl Fn(&Cx, &ButtonOption) + 'static) -> Self {
        self.action = Rc::new(action);
        self
    }
    pub fn build(self) -> Rc<ButtonOption> {
        Rc::new_cyclic(|this| ButtonOption {
            this: this.clone(),
            name: self.name,
            description: self.description,
            available: Cell::new(self.available),
            action: self.action,
            controller: ActionController { text: self.text, centered: self.centered, silent: self.silent },
        })
    }
}
