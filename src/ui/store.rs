//! Holds the application state and tells the views when it changes.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use crate::state::AppState;

type Listener = Box<dyn Fn(&AppState)>;

/// A shared handle on the state. Cloning it does not copy the state.
///
/// Listeners must hold their widgets weakly: widgets keep the store alive
/// through their callbacks, so a strong reference back would never be freed.
#[derive(Clone, Default)]
pub(crate) struct Store(Rc<Inner>);

/// A handle that does not keep the state alive, for listeners that change it.
#[derive(Clone)]
pub(crate) struct WeakStore(Weak<Inner>);

impl WeakStore {
    pub(crate) fn upgrade(&self) -> Option<Store> {
        self.0.upgrade().map(Store)
    }
}

#[derive(Default)]
struct Inner {
    state: RefCell<AppState>,
    listeners: RefCell<Vec<Listener>>,
}

impl Store {
    pub(crate) fn downgrade(&self) -> WeakStore {
        WeakStore(Rc::downgrade(&self.0))
    }

    /// Call `listener` now, and again after every change.
    pub(crate) fn subscribe(&self, listener: impl Fn(&AppState) + 'static) {
        listener(&self.snapshot());
        self.0.listeners.borrow_mut().push(Box::new(listener));
    }

    /// Listeners are only called when something changed, since most polls of
    /// the daemon bring nothing new.
    pub(crate) fn update(&self, change: impl FnOnce(&mut AppState)) {
        let before = self.snapshot();
        change(&mut self.0.state.borrow_mut());
        let snapshot = self.snapshot();
        if snapshot == before {
            return;
        }
        for listener in self.0.listeners.borrow().iter() {
            listener(&snapshot);
        }
    }

    /// Look at the state without copying it.
    pub(crate) fn read<T>(&self, look: impl FnOnce(&AppState) -> T) -> T {
        look(&self.0.state.borrow())
    }

    /// A copy, so that no borrow is held while a listener runs: a widget signal
    /// fired by a listener may well update the state again.
    fn snapshot(&self) -> AppState {
        self.0.state.borrow().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::Connection;

    #[test]
    fn a_listener_sees_the_current_state_and_each_change_once() {
        let store = Store::default();
        let seen = Rc::new(RefCell::new(Vec::new()));
        let record = Rc::clone(&seen);

        store.subscribe(move |state| record.borrow_mut().push(state.connection.clone()));
        store.update(|state| state.connection = Connection::Reachable);
        // Changes nothing, so the listener is not called again.
        store.update(|state| state.connection = Connection::Reachable);

        assert_eq!(
            *seen.borrow(),
            [Connection::Checking, Connection::Reachable]
        );
    }
}
