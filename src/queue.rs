//! Warteschlange für Hintergrund-Arbeiter: Arbeiter schlafen, bis es etwas zu
//! tun gibt (statt alle paar Millisekunden nachzusehen).

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};

pub struct WorkQueue<T> {
    q: Mutex<VecDeque<T>>,
    cv: Condvar,
}

impl<T> Default for WorkQueue<T> {
    fn default() -> Self {
        Self { q: Mutex::new(VecDeque::new()), cv: Condvar::new() }
    }
}

impl<T> WorkQueue<T> {
    pub fn push(&self, item: T) {
        self.q.lock().unwrap().push_back(item);
        self.cv.notify_one();
    }

    /// Wie viele Aufgaben warten.
    pub fn len(&self) -> usize {
        self.q.lock().unwrap().len()
    }

    /// Nächste Aufgabe; wartet, bis eine da ist.
    pub fn pop(&self) -> T {
        let mut g = self.q.lock().unwrap();
        loop {
            if let Some(t) = g.pop_front() {
                return t;
            }
            g = self.cv.wait(g).unwrap();
        }
    }
}
