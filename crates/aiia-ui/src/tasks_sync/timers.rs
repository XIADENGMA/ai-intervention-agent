//! Named timers for the two machines, and the place where a guard waits to be dropped.
//!
//! Both machines keep one timer per name and say `SetTimer` and `ClearTimer`. A slot holds the
//! token of the timer that is set. Setting a name again drops the old token, and so does
//! clearing it.
//!
//! A token must not be dropped while its own callback runs: the browser still holds the closure
//! that the guard frees. The machines do this all the time. The poll timer sets the next poll
//! from inside the poll, and the leader's heartbeat clears itself when the tab steps down. The
//! slot therefore knows which timer is firing. A token that is retired from inside its own
//! callback goes to the [`Graveyard`] and is dropped a microtask later, when the callback has
//! returned.
//!
//! A timer that was replaced or cleared may still fire in the short time before its token is
//! dropped. Every timer carries a number, and a firing whose number is not the one of the slot
//! does nothing.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use aiia_ui_web::spawn::Spawner;
use aiia_ui_web::timers::{Scheduler, TimerToken};

/// Guards that cannot be dropped yet. [`Graveyard::bury`] keeps one until the running callback
/// has returned.
#[derive(Clone)]
pub struct Graveyard {
    items: Rc<RefCell<Vec<Box<dyn Any>>>>,
    spawner: Rc<dyn Spawner>,
}

impl Graveyard {
    pub fn new(spawner: Rc<dyn Spawner>) -> Self {
        Self {
            items: Rc::default(),
            spawner,
        }
    }

    /// Keep `item` until the end of the current callback, then drop it.
    pub fn bury(&self, item: Box<dyn Any>) {
        self.items.borrow_mut().push(item);
        let items = Rc::clone(&self.items);
        self.spawner.spawn(Box::pin(async move {
            // Taken out of the cell first: a guard that goes may touch the page, and the page
            // may bury another one.
            let dead = std::mem::take(&mut *items.borrow_mut());
            drop(dead);
        }));
    }

    /// How many guards wait to be dropped.
    pub fn len(&self) -> usize {
        self.items.borrow().len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.borrow().is_empty()
    }
}

struct Slot {
    number: u64,
    token: TimerToken,
}

/// What a timer says when it fires: its number, so that the owner can tell a stale firing.
pub type OnFire = Rc<dyn Fn(u64)>;

/// The timers of a driver, by name. A name is an index below the count that [`TimerSlots::new`]
/// was given.
pub struct TimerSlots {
    scheduler: Rc<dyn Scheduler>,
    yard: Graveyard,
    next_number: Cell<u64>,
    slots: RefCell<Vec<Option<Slot>>>,
    /// One-shot timers that queue up under one name: each firing takes the oldest request of the
    /// board.
    queued: RefCell<Vec<(usize, u64, TimerToken)>>,
    firing: Cell<Option<(usize, u64)>>,
}

impl TimerSlots {
    pub fn new(scheduler: Rc<dyn Scheduler>, yard: Graveyard, names: usize) -> Self {
        Self {
            scheduler,
            yard,
            next_number: Cell::new(1),
            slots: RefCell::new((0..names).map(|_| None).collect()),
            queued: RefCell::new(Vec::new()),
            firing: Cell::new(None),
        }
    }

    fn make(&self, delay_ms: u32, repeat: bool, on_fire: OnFire) -> (u64, TimerToken) {
        let number = self.next_number.get();
        self.next_number.set(number + 1);
        let token = if repeat {
            self.scheduler
                .every(delay_ms, Box::new(move || on_fire(number)))
        } else {
            self.scheduler
                .after(delay_ms, Box::new(move || on_fire(number)))
        };
        (number, token)
    }

    /// `setTimeout` or `setInterval` under `name`. A timer that the name held is cleared first.
    pub fn set(&self, name: usize, delay_ms: u32, repeat: bool, on_fire: OnFire) {
        self.clear(name);
        let (number, token) = self.make(delay_ms, repeat, on_fire);
        if let Some(slot) = self.slots.borrow_mut().get_mut(name) {
            *slot = Some(Slot { number, token });
        }
    }

    /// A one-shot timer that does not replace the others of its name.
    pub fn queue(&self, name: usize, delay_ms: u32, on_fire: OnFire) {
        let (number, token) = self.make(delay_ms, false, on_fire);
        self.queued.borrow_mut().push((name, number, token));
    }

    /// `clearTimeout` and `clearInterval` of the timer that `name` holds, if any.
    pub fn clear(&self, name: usize) {
        let old = self.slots.borrow_mut().get_mut(name).and_then(Option::take);
        if let Some(old) = old {
            self.retire(name, old.number, old.token);
        }
    }

    /// `clear` for every name, and for the queued timers too. The end of the page uses it.
    pub fn clear_all(&self) {
        let named: Vec<(usize, Slot)> = self
            .slots
            .borrow_mut()
            .iter_mut()
            .enumerate()
            .filter_map(|(name, slot)| slot.take().map(|slot| (name, slot)))
            .collect();
        let queued = std::mem::take(&mut *self.queued.borrow_mut());
        for (name, slot) in named {
            self.retire(name, slot.number, slot.token);
        }
        for (name, number, token) in queued {
            self.retire(name, number, token);
        }
    }

    /// Whether `name` holds a timer. A one-shot that has fired still counts, as in the page.
    pub fn is_set(&self, name: usize) -> bool {
        self.slots
            .borrow()
            .get(name)
            .is_some_and(|slot| slot.is_some())
    }

    /// How many timers are held, queued ones included.
    pub fn held(&self) -> usize {
        self.slots
            .borrow()
            .iter()
            .filter(|slot| slot.is_some())
            .count()
            + self.queued.borrow().len()
    }

    /// Whether the timer of this number is the one that its name holds now.
    fn is_current(&self, name: usize, number: u64) -> bool {
        self.slots
            .borrow()
            .get(name)
            .and_then(Option::as_ref)
            .is_some_and(|slot| slot.number == number)
            || self
                .queued
                .borrow()
                .iter()
                .any(|(queued_name, queued_number, _)| {
                    *queued_name == name && *queued_number == number
                })
    }

    /// A timer fired. `run` happens only when the timer is still the one of its name, and the
    /// slot knows during `run` that this timer is the one that is firing.
    pub fn fire(&self, name: usize, number: u64, run: impl FnOnce()) {
        if !self.is_current(name, number) {
            return;
        }
        let before = self.firing.replace(Some((name, number)));
        run();
        self.firing.set(before);
        // A queued one-shot is spent when it has fired. Its token is still in its own callback.
        let spent = {
            let mut queued = self.queued.borrow_mut();
            queued
                .iter()
                .position(|(queued_name, queued_number, _)| {
                    *queued_name == name && *queued_number == number
                })
                .map(|index| queued.remove(index))
        };
        if let Some((_, _, token)) = spent {
            self.yard.bury(Box::new(token));
        }
    }

    fn retire(&self, name: usize, number: u64, token: TimerToken) {
        if self.firing.get() == Some((name, number)) {
            self.yard.bury(Box::new(token));
        } else {
            drop(token);
        }
    }
}

#[cfg(test)]
mod tests {
    use aiia_ui_web::spawn::ManualSpawner;
    use aiia_ui_web::timers::ManualScheduler;

    use super::*;

    const A: usize = 0;
    const B: usize = 1;

    struct World {
        scheduler: ManualScheduler,
        spawner: ManualSpawner,
        slots: Rc<TimerSlots>,
        log: Rc<RefCell<Vec<String>>>,
    }

    fn world() -> World {
        let scheduler = ManualScheduler::new();
        let spawner = ManualSpawner::new();
        let yard = Graveyard::new(Rc::new(spawner.clone()));
        let slots = Rc::new(TimerSlots::new(Rc::new(scheduler.clone()), yard, 3));
        World {
            scheduler,
            spawner,
            slots,
            log: Rc::default(),
        }
    }

    impl World {
        /// A timer callback that runs `body` when its firing is current.
        fn on_fire(&self, name: usize, label: &'static str, body: impl Fn() + 'static) -> OnFire {
            let slots = Rc::clone(&self.slots);
            let log = Rc::clone(&self.log);
            let body = Rc::new(body);
            Rc::new(move |number| {
                let log = Rc::clone(&log);
                let body = Rc::clone(&body);
                slots.fire(name, number, move || {
                    log.borrow_mut().push(label.to_owned());
                    body();
                });
            })
        }

        fn logged(&self) -> Vec<String> {
            self.log.borrow().clone()
        }
    }

    #[test]
    fn a_timer_fires_once_and_a_set_replaces_the_one_before() {
        let world = world();
        world
            .slots
            .set(A, 100, false, world.on_fire(A, "first", || {}));
        world.scheduler.advance(50);
        world
            .slots
            .set(A, 100, false, world.on_fire(A, "second", || {}));
        world.scheduler.advance(99);
        assert!(world.logged().is_empty(), "the first one was cancelled");
        world.scheduler.advance(1);
        assert_eq!(world.logged(), ["second"]);
        assert!(
            world.slots.is_set(A),
            "a fired one-shot still counts as set"
        );
        world.scheduler.advance(1000);
        assert_eq!(world.logged(), ["second"]);
    }

    #[test]
    fn clear_stops_the_timer_and_is_safe_when_it_has_fired() {
        let world = world();
        world.slots.set(A, 10, false, world.on_fire(A, "a", || {}));
        world.slots.clear(A);
        world.scheduler.advance(50);
        assert!(world.logged().is_empty());
        world.slots.clear(A);
        world.slots.clear(B);
        assert!(!world.slots.is_set(A));
    }

    #[test]
    fn an_interval_repeats_until_it_is_cleared() {
        let world = world();
        world
            .slots
            .set(A, 1000, true, world.on_fire(A, "tick", || {}));
        world.scheduler.advance(3500);
        assert_eq!(world.logged().len(), 3);
        world.slots.clear(A);
        world.scheduler.advance(5000);
        assert_eq!(world.logged().len(), 3);
        assert_eq!(world.scheduler.pending(), 0);
    }

    #[test]
    fn a_timer_that_sets_its_own_name_again_is_not_dropped_inside_its_callback() {
        let world = world();
        let slots = Rc::clone(&world.slots);
        let again = world.on_fire(A, "next", || {});
        world.slots.set(
            A,
            10,
            false,
            world.on_fire(A, "poll", move || {
                // The poll sets the next poll from inside the poll.
                slots.set(A, 10, false, Rc::clone(&again));
            }),
        );
        world.scheduler.advance(10);
        assert_eq!(world.logged(), ["poll"]);
        assert_eq!(
            world.slots.yard.len(),
            1,
            "the token of the poll that is running waits in the graveyard"
        );
        world.spawner.run_until_stalled();
        assert!(world.slots.yard.is_empty());
        world.scheduler.advance(10);
        assert_eq!(world.logged(), ["poll", "next"]);
    }

    #[test]
    fn an_interval_that_clears_itself_goes_to_the_graveyard_and_does_not_fire_again() {
        let world = world();
        let slots = Rc::clone(&world.slots);
        world.slots.set(
            A,
            10,
            true,
            world.on_fire(A, "beat", move || slots.clear(A)),
        );
        world.scheduler.advance(10);
        assert_eq!(world.slots.yard.len(), 1);
        // The interval still runs in the scheduler until the sweep, and its firings count for
        // nothing.
        world.scheduler.advance(30);
        assert_eq!(world.logged(), ["beat"]);
        world.spawner.run_until_stalled();
        assert_eq!(world.scheduler.pending(), 0);
    }

    #[test]
    fn clearing_another_name_from_a_callback_drops_at_once() {
        let world = world();
        world.slots.set(B, 100, false, world.on_fire(B, "b", || {}));
        let slots = Rc::clone(&world.slots);
        world
            .slots
            .set(A, 10, false, world.on_fire(A, "a", move || slots.clear(B)));
        world.scheduler.advance(10);
        assert!(world.slots.yard.is_empty());
        assert_eq!(world.scheduler.pending(), 0, "the timer of B went with it");
    }

    #[test]
    fn queued_one_shots_do_not_replace_each_other_and_are_spent_when_they_fire() {
        let world = world();
        let slots = Rc::clone(&world.slots);
        let log = Rc::clone(&world.log);
        for label in ["one", "two"] {
            let slots = Rc::clone(&slots);
            let log = Rc::clone(&log);
            world.slots.queue(
                2,
                0,
                Rc::new(move |number| {
                    let log = Rc::clone(&log);
                    slots.fire(2, number, move || log.borrow_mut().push(label.to_owned()));
                }),
            );
        }
        assert_eq!(world.slots.held(), 2);
        world.scheduler.advance(0);
        assert_eq!(world.logged(), ["one", "two"]);
        assert_eq!(world.slots.held(), 0);
        world.spawner.run_until_stalled();
        assert!(world.slots.yard.is_empty());
    }

    #[test]
    fn a_firing_that_nobody_holds_any_more_does_nothing() {
        let world = world();
        let ran = Rc::new(Cell::new(false));
        let flag = Rc::clone(&ran);
        world.slots.fire(A, 99, move || flag.set(true));
        assert!(!ran.get());
    }

    #[test]
    fn the_graveyard_drops_a_guard_after_the_callback_and_only_then() {
        struct Probe(Rc<Cell<u32>>);
        impl Drop for Probe {
            fn drop(&mut self) {
                self.0.set(self.0.get() + 1);
            }
        }
        let spawner = ManualSpawner::new();
        let yard = Graveyard::new(Rc::new(spawner.clone()));
        let drops = Rc::new(Cell::new(0));
        yard.bury(Box::new(Probe(Rc::clone(&drops))));
        assert_eq!(drops.get(), 0);
        assert_eq!(yard.len(), 1);
        spawner.run_until_stalled();
        assert_eq!(drops.get(), 1);
        assert!(yard.is_empty());
    }
}
