//! Sequence numbers for terminal output. Every chunk broadcast to clients carries one,
//! and the screen snapshot in `get:terminals` says which chunk it goes up to. A client
//! buffers live output that arrives before its terminal view exists and drops what
//! the snapshot already has: no gaps, no duplicates.
//!
//! Each terminal numbers its chunks under a lock, and hands them to its screen emulator
//! (`screen`) under the same lock, so the emulator sees them in sequence order, and
//! resizes (`TerminalOutput::in_order`) at the right point between them.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub struct OutputLog {
    last: AtomicU64,
    terminals: Mutex<HashMap<i64, Arc<TerminalOutput>>>,
}

impl OutputLog {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    fn next_seq(&self) -> u64 {
        self.last.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn terminal(&self, terminal_id: i64) -> Arc<TerminalOutput> {
        self.terminals.lock().unwrap().entry(terminal_id).or_default().clone()
    }

    /// A deleted terminal.
    pub fn forget(&self, terminal_id: i64) {
        self.terminals.lock().unwrap().remove(&terminal_id);
    }
}

#[derive(Default)]
pub struct TerminalOutput {
    /// Sequence number of the newest chunk.
    last_seq: Mutex<u64>,
}

impl TerminalOutput {
    /// Number a chunk and hand its number to `deliver` (broadcast it, feed the screen),
    /// in order with every other chunk and `in_order` call of this terminal.
    ///
    /// `deliver` runs under this terminal's lock, which isn't reentrant: calling this
    /// terminal's `emit`, `in_order` or `last_seq` from it deadlocks.
    pub fn emit(&self, log: &OutputLog, deliver: impl FnOnce(u64)) {
        let mut last = self.last_seq.lock().unwrap();
        let seq = log.next_seq();
        deliver(seq);
        *last = seq;
    }

    /// Run `f` between two chunks (e.g. tell the screen about a resize). Under the same
    /// lock as `emit`'s `deliver`, with the same rule.
    pub fn in_order<T>(&self, f: impl FnOnce() -> T) -> T {
        let _last = self.last_seq.lock().unwrap();
        f()
    }

    /// Sequence number of the newest chunk (0 if none yet).
    pub fn last_seq(&self) -> u64 {
        *self.last_seq.lock().unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunks_are_numbered_in_order() {
        let log = OutputLog::new();
        let (a, b) = (log.terminal(1), log.terminal(2));
        let sent = Mutex::new(Vec::new());
        a.emit(&log, |seq| sent.lock().unwrap().push(seq));
        b.emit(&log, |seq| sent.lock().unwrap().push(seq));
        a.emit(&log, |seq| sent.lock().unwrap().push(seq));
        assert_eq!(*sent.lock().unwrap(), vec![1, 2, 3]);
        assert_eq!((a.last_seq(), b.last_seq(), log.terminal(3).last_seq()), (3, 2, 0));
    }
}
