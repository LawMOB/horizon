//! `Binding` and `StateManager`.

use std::cell::RefCell;
use std::rc::Rc;

/// `Binding`: the default, and how to read and write the real value.
pub struct Binding<T> {
    pub default: T,
    get: Rc<dyn Fn() -> T>,
    set: Rc<dyn Fn(T)>,
}

impl<T: Clone> Clone for Binding<T> {
    fn clone(&self) -> Self {
        Binding { default: self.default.clone(), get: self.get.clone(), set: self.set.clone() }
    }
}

impl<T: Clone> Binding<T> {
    pub fn generic(default: T, get: impl Fn() -> T + 'static, set: impl Fn(T) + 'static) -> Self {
        Binding { default, get: Rc::new(get), set: Rc::new(set) }
    }
    /// `Binding.immutable`.
    pub fn immutable(value: T) -> Self
    where
        T: 'static,
    {
        let v = value.clone();
        Self::generic(value, move || v.clone(), |_| {})
    }
    pub fn get_value(&self) -> T {
        (self.get)()
    }
    pub fn set_value(&self, value: T) {
        (self.set)(value)
    }
}

enum Kind<T> {
    /// `SimpleStateManager`: holds a pending value until `apply`.
    Simple,
    /// `InstantStateManager`: writes at once, and remembers the value it started from.
    Instant { previous: T, requires_save: bool },
    /// `ImmutableStateManager`.
    Immutable,
}

/// `StateManager`. `set` answers whether the value changed, which is when the Java state listener
/// fires; the option passes that on to its own listeners.
pub struct StateManager<T> {
    pub binding: Binding<T>,
    pending: RefCell<T>,
    kind: RefCell<Kind<T>>,
}

impl<T: Clone + PartialEq + 'static> StateManager<T> {
    pub fn create_simple(binding: Binding<T>) -> Self {
        let pending = RefCell::new(binding.get_value());
        StateManager { binding, pending, kind: RefCell::new(Kind::Simple) }
    }
    pub fn create_instant(binding: Binding<T>) -> Self {
        let pending = RefCell::new(binding.get_value());
        let previous = binding.get_value();
        StateManager { binding, pending, kind: RefCell::new(Kind::Instant { previous, requires_save: false }) }
    }
    pub fn create_immutable(value: T) -> Self {
        StateManager { binding: Binding::immutable(value.clone()), pending: RefCell::new(value), kind: RefCell::new(Kind::Immutable) }
    }
    #[must_use]
    pub fn set(&self, value: T) -> bool {
        if matches!(*self.kind.borrow(), Kind::Immutable) {
            return false;
        }
        let changed = *self.pending.borrow() != value;
        let instant = matches!(*self.kind.borrow(), Kind::Instant { .. });
        if instant {
            // Before the pending value moves, as in Java; it may call back into other options.
            self.binding.set_value(value.clone());
        }
        *self.pending.borrow_mut() = value.clone();
        if let Kind::Instant { previous, requires_save } = &mut *self.kind.borrow_mut() {
            let is_previous = *previous == value;
            if is_previous {
                *requires_save = false;
            } else if changed {
                *requires_save = true;
            }
        }
        changed
    }
    pub fn get(&self) -> T {
        self.pending.borrow().clone()
    }
    pub fn apply(&self) {
        if let Kind::Instant { requires_save, .. } = &mut *self.kind.borrow_mut() {
            *requires_save = false;
            return;
        }
        if matches!(*self.kind.borrow(), Kind::Simple) {
            self.binding.set_value(self.get());
        }
    }
    #[must_use]
    pub fn reset_to_default(&self) -> bool {
        self.set(self.binding.default.clone())
    }
    #[must_use]
    pub fn sync(&self) -> bool {
        let value = match &*self.kind.borrow() {
            Kind::Simple => self.binding.get_value(),
            Kind::Instant { previous, .. } => previous.clone(),
            Kind::Immutable => return false,
        };
        self.set(value)
    }
    pub fn is_synced(&self) -> bool {
        match &*self.kind.borrow() {
            Kind::Simple => self.binding.get_value() == *self.pending.borrow(),
            Kind::Instant { requires_save, .. } => !requires_save,
            Kind::Immutable => true,
        }
    }
    pub fn is_default(&self) -> bool {
        matches!(*self.kind.borrow(), Kind::Immutable) || self.binding.default == *self.pending.borrow()
    }
}
