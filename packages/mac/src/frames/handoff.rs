use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// An item that can take the place of an older one not yet taken, keeping what still matters of it.
pub(crate) trait Newest {
    #[must_use]
    fn over(self, older: Self) -> Self;
}

/// Holds at most one item: a newer one takes the place of the one not yet taken.
#[derive(Debug)]
pub(crate) struct Slot<T> {
    state: Mutex<Pending<T>>,
    ready: Condvar,
}

#[derive(Debug)]
struct Pending<T> {
    newest: Option<T>,
    closed: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Wait<T> {
    Newer(T),
    Due,
    Closed,
}

impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            state: Mutex::new(Pending {
                newest: None,
                closed: false,
            }),
            ready: Condvar::new(),
        }
    }
}

impl<T: Newest> Slot<T> {
    /// Never waits on the taker. After `close`, the item is dropped.
    pub(crate) fn put(&self, item: T) {
        let refused = {
            let mut state = self.lock();
            if state.closed {
                Some(item)
            } else {
                state.newest = Some(match state.newest.take() {
                    Some(older) => item.over(older),
                    None => item,
                });
                None
            }
        };
        self.ready.notify_one();
        drop(refused);
    }

    /// Waits for an item; `None` once closed.
    pub(crate) fn take(&self) -> Option<T> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return None;
            }
            if let Some(item) = state.newest.take() {
                return Some(item);
            }
            state = self
                .ready
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Waits for an item until `due`.
    pub(crate) fn take_until(&self, due: Instant) -> Wait<T> {
        let mut state = self.lock();
        loop {
            if state.closed {
                return Wait::Closed;
            }
            if let Some(item) = state.newest.take() {
                return Wait::Newer(item);
            }
            let Some(left) = due
                .checked_duration_since(Instant::now())
                .filter(|left| !left.is_zero())
            else {
                return Wait::Due;
            };
            state = self
                .ready
                .wait_timeout(state, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    pub(crate) fn close(&self) {
        let dropped = {
            let mut state = self.lock();
            state.closed = true;
            state.newest.take()
        };
        self.ready.notify_all();
        drop(dropped);
    }

    fn lock(&self) -> MutexGuard<'_, Pending<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use crate::frames::handoff::{Newest, Slot, Wait};

    /// Keeps the newer number and counts how many it took the place of.
    #[derive(Debug, PartialEq, Eq)]
    struct Item(u8, u8);

    impl Newest for Item {
        fn over(self, older: Self) -> Self {
            Self(self.0, older.1 + 1)
        }
    }

    #[test]
    fn a_newer_item_takes_the_place_of_the_one_not_taken() {
        let slot = Slot::default();
        slot.put(Item(1, 0));
        slot.put(Item(2, 0));
        slot.put(Item(3, 0));
        assert_eq!(slot.take(), Some(Item(3, 2)));
    }

    #[test]
    fn a_closed_slot_gives_nothing_and_drops_what_comes() {
        let slot = Slot::default();
        slot.put(Item(1, 0));
        slot.close();
        slot.put(Item(2, 0));
        assert_eq!(slot.take(), None);
        assert_eq!(slot.take_until(Instant::now()), Wait::Closed);
    }

    #[test]
    fn a_waiting_taker_gets_the_item_put_later() {
        let slot = Arc::new(Slot::default());
        let taker = {
            let slot = Arc::clone(&slot);
            thread::spawn(move || slot.take())
        };
        slot.put(Item(7, 0));
        assert_eq!(taker.join().ok().flatten(), Some(Item(7, 0)));
    }

    #[test]
    fn closing_wakes_a_waiting_taker() {
        let slot: Arc<Slot<Item>> = Arc::new(Slot::default());
        let taker = {
            let slot = Arc::clone(&slot);
            thread::spawn(move || slot.take())
        };
        slot.close();
        assert_eq!(taker.join().ok().flatten(), None);
    }

    #[test]
    fn waiting_until_a_time_gives_a_pending_item_or_says_it_is_due() {
        let slot = Slot::default();
        slot.put(Item(4, 0));
        assert_eq!(slot.take_until(Instant::now()), Wait::Newer(Item(4, 0)));
        let due = Instant::now() + Duration::from_millis(20);
        assert_eq!(slot.take_until(due), Wait::Due);
        assert!(Instant::now() >= due, "waited until the time");
    }
}
