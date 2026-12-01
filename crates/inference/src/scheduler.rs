//! One request at a time. Foreground requests (the DM is waiting) go before background ones (embedding
//! refresh); within a priority, arrival order.

use std::collections::BTreeSet;
use std::sync::{Condvar, Mutex};

/// How urgent a request is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    /// The DM is waiting for it.
    Foreground = 0,
    /// Background work such as embedding refresh; yields to every foreground request.
    Background = 1,
}

#[derive(Default)]
struct Queue {
    next_ticket: u64,
    waiting: BTreeSet<(Priority, u64)>,
    busy: bool,
}

#[derive(Default)]
pub(crate) struct Scheduler {
    queue: Mutex<Queue>,
    turn: Condvar,
}

/// Marks the scheduler free again when the work ends, even by a panic.
struct Turn<'a>(&'a Scheduler);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let mut queue = self.0.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.busy = false;
        self.0.turn.notify_all();
    }
}

impl Scheduler {
    /// Waits for this request's turn, runs it, and lets the next one go.
    pub(crate) fn run<R>(&self, priority: Priority, work: impl FnOnce() -> R) -> R {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        let ticket = (priority, queue.next_ticket);
        queue.next_ticket += 1;
        queue.waiting.insert(ticket);
        while queue.busy || queue.waiting.first() != Some(&ticket) {
            queue = self.turn.wait(queue).unwrap_or_else(|e| e.into_inner());
        }
        queue.waiting.remove(&ticket);
        queue.busy = true;
        drop(queue);
        let _turn = Turn(self);
        work()
    }
}
