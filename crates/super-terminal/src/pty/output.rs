//! Sequence numbers for terminal output. Every chunk broadcast to clients carries one,
//! and the log snapshot in `get:terminals` says which chunk it goes up to. A client
//! buffers live output that arrives before its terminal view exists and drops what
//! the snapshot already has: no gaps, no duplicates.
//!
//! A snapshot is the saved logs plus output that was broadcast but isn't saved yet,
//! taken while neither the reader (broadcasting) nor the writer (saving) can move.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::Result;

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
    /// Sequence number of the last chunk saved to the database. Held while saving and
    /// while taking a snapshot.
    saved: tokio::sync::Mutex<u64>,
    unsaved: Mutex<Unsaved>,
    /// PTY size last recorded in the output (see `size_marker`).
    size: Mutex<Option<(u16, u16)>>,
}

/// Broadcast but not yet saved, oldest first.
#[derive(Default)]
struct Unsaved {
    chunks: VecDeque<(u64, String)>,
    last_seq: u64,
}

impl TerminalOutput {
    /// Number a chunk, hand it to `broadcast` and keep it until it is saved. Under the
    /// lock, so a snapshot sees a chunk exactly if it was broadcast before.
    pub fn emit(&self, log: &OutputLog, data: &str, broadcast: impl FnOnce(u64)) {
        let mut unsaved = self.unsaved.lock().unwrap();
        let seq = log.next_seq();
        broadcast(seq);
        unsaved.chunks.push_back((seq, data.to_string()));
        unsaved.last_seq = seq;
    }

    /// Record that the PTY is now `cols`×`rows`. True if that differs from the size
    /// recorded last, i.e. a size marker should go into the output.
    pub fn set_size(&self, cols: u16, rows: u16) -> bool {
        let mut size = self.size.lock().unwrap();
        let changed = *size != Some((cols, rows));
        *size = Some((cols, rows));
        changed
    }

    /// A new process starts: its output must record its size again.
    pub fn reset_size(&self) {
        *self.size.lock().unwrap() = None;
    }

    /// Sequence number of the newest chunk (to save up to).
    pub fn last_seq(&self) -> u64 {
        self.unsaved.lock().unwrap().last_seq
    }

    /// Save the chunks up to `upto` with `save`. They stay in the snapshot until saved;
    /// on failure they are dropped (memory must stay bounded) and the error returned.
    pub async fn save_upto<F, Fut>(&self, upto: u64, save: F) -> Result<()>
    where
        F: FnOnce(String) -> Fut,
        Fut: Future<Output = Result<()>>,
    {
        let mut saved = self.saved.lock().await;
        if upto <= *saved {
            return Ok(());
        }
        let text: String = {
            let unsaved = self.unsaved.lock().unwrap();
            unsaved.chunks.iter().take_while(|(seq, _)| *seq <= upto).map(|(_, d)| d.as_str()).collect()
        };
        let result = if text.is_empty() { Ok(()) } else { save(text).await };
        let mut unsaved = self.unsaved.lock().unwrap();
        while unsaved.chunks.front().is_some_and(|(seq, _)| *seq <= upto) {
            unsaved.chunks.pop_front();
        }
        *saved = upto;
        result
    }

    /// The saved logs (`read_saved`) plus unsaved output, and the sequence number of the
    /// newest chunk included.
    pub async fn snapshot<T, F, Fut>(&self, read_saved: F) -> Result<(T, String, u64)>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        let saved = self.saved.lock().await;
        let logs = read_saved().await?;
        let unsaved = self.unsaved.lock().unwrap();
        let text = unsaved.chunks.iter().map(|(_, d)| d.as_str()).collect();
        Ok((logs, text, unsaved.last_seq.max(*saved)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn snapshot_has_everything_broadcast_before_it() {
        let log = OutputLog::new();
        let out = log.terminal(1);
        let db = Mutex::new(String::new());
        let sent = Mutex::new(Vec::new());
        for chunk in ["a", "b", "c"] {
            out.emit(&log, chunk, |seq| sent.lock().unwrap().push(seq));
        }
        // Save "a" and "b" only.
        out.save_upto(2, |text| {
            db.lock().unwrap().push_str(&text);
            async { Ok(()) }
        })
        .await
        .unwrap();
        let (saved, unsaved, seq) = out.snapshot(|| async { Ok(db.lock().unwrap().clone()) }).await.unwrap();
        assert_eq!((saved.as_str(), unsaved.as_str(), seq), ("ab", "c", 3));
        // Later output is newer than the snapshot.
        out.emit(&log, "d", |seq| assert!(seq > 3));
        assert_eq!(*sent.lock().unwrap(), vec![1, 2, 3]);
        // Saving again is a no-op for what's saved.
        out.save_upto(2, |_| async { panic!("nothing to save") }).await.unwrap();
    }

    #[test]
    fn size_changes_only_when_different() {
        let out = TerminalOutput::default();
        assert!(out.set_size(80, 24));
        assert!(!out.set_size(80, 24));
        assert!(out.set_size(100, 24));
        out.reset_size();
        assert!(out.set_size(100, 24), "a new process records its size again");
    }

    #[tokio::test]
    async fn failed_saves_are_dropped() {
        let log = OutputLog::new();
        let out = log.terminal(1);
        out.emit(&log, "x", |_| {});
        assert!(out.save_upto(1, |_| async { anyhow::bail!("disk full") }).await.is_err());
        let (_, unsaved, seq) = out.snapshot(|| async { Ok(()) }).await.unwrap();
        assert_eq!((unsaved.as_str(), seq), ("", 1));
    }
}
