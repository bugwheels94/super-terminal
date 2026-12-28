//! Each terminal's screen, kept by a terminal emulator on the server (libghostty-vt, see
//! `vt`), like VS Code's pty host keeps a headless xterm.js per terminal. The emulator
//! sees every chunk of output and every resize in order (see `pty::output`), so it holds
//! the screen as the terminal view shows it. Restores send its snapshot.
//!
//! One thread per terminal owns its emulator (libghostty-vt objects stay on the thread
//! that made it) and lives as long as the terminal, across restarts of its shell. It
//! saves its screen to the database when output pauses, when the shell exits and when
//! the server stops; a new server restores from it. Saved with it: the screen as text
//! (`vt::Screen::format`), which a new libghostty-vt version starts from when it can't
//! read the old version's snapshot.
//!
//! Windows has no emulator yet (no MSVC build of libghostty-vt has been tried): there
//! `Screens` does nothing and restored views start empty.

#[cfg(not(windows))]
mod vt;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sqlx::SqlitePool;

use crate::pty::output::TerminalOutput;

/// A screen to restore a terminal view from.
pub struct ScreenSnapshot {
    pub cols: u16,
    pub rows: u16,
    /// libghostty-vt version that wrote `data`; the view must have the same.
    pub lib_version: &'static str,
    pub data: Vec<u8>,
    /// Sequence number of the newest output chunk in the snapshot (see `OutputLog`).
    pub seq: u64,
}

/// The commands the shell integration marked on a terminal's screen (see
/// `vt::Screen::commands`), by row: 0 is the oldest row of the scrollback, `total` rows in
/// all. Views count rows from the bottom to match them to theirs: their oldest rows can
/// differ (scrollback is trimmed in whole pages).
#[derive(serde::Serialize)]
pub struct ScreenCommands {
    pub total: u32,
    pub commands: Vec<CommandRows>,
}

#[cfg(not(windows))]
pub use vt::CommandRows;
#[cfg(windows)]
#[derive(serde::Serialize)]
pub struct CommandRows {}

type Reply<T> = tokio::sync::oneshot::Sender<Option<T>>;

enum Event {
    Output { seq: u64, data: String },
    Resize { cols: u16, rows: u16 },
    Snapshot(Reply<ScreenSnapshot>),
    Size(Reply<(u16, u16)>),
    Commands(Reply<ScreenCommands>),
    /// Save the snapshot now (if it changed), then acknowledge.
    Save(Option<tokio::sync::oneshot::Sender<()>>),
    /// Forget the screen's contents (the project's saved screens were cleared).
    Clear,
    Stop,
}

struct Entry {
    project_id: i64,
    events: std::sync::mpsc::Sender<Event>,
}

pub struct Screens {
    pool: SqlitePool,
    terminals: Mutex<HashMap<i64, Entry>>,
    /// Held while a screen is being created, so two requests don't create two.
    creating: tokio::sync::Mutex<()>,
}

impl Screens {
    pub fn new(pool: SqlitePool) -> Arc<Self> {
        Arc::new(Self { pool, terminals: Mutex::default(), creating: Default::default() })
    }

    fn send(&self, terminal_id: i64, event: Event) -> bool {
        let terminals = self.terminals.lock().unwrap();
        terminals.get(&terminal_id).is_some_and(|e| e.events.send(event).is_ok())
    }

    /// Start keeping a terminal's screen, restored from what was saved, unless it is kept
    /// already. Before its output is emitted.
    pub async fn ensure(&self, terminal_id: i64, project_id: i64) {
        #[cfg(not(windows))]
        {
            let _creating = self.creating.lock().await;
            if self.terminals.lock().unwrap().contains_key(&terminal_id) {
                return;
            }
            let seed = worker::load_seed(&self.pool, terminal_id, project_id).await;
            let events = worker::start(self.pool.clone(), terminal_id, seed);
            self.terminals.lock().unwrap().insert(terminal_id, Entry { project_id, events });
        }
        #[cfg(windows)]
        let _ = (terminal_id, project_id, &self.creating);
    }

    /// A chunk of the terminal's output, numbered `seq`. Called in sequence order (under
    /// the `OutputLog` lock that numbers it).
    pub fn output(&self, terminal_id: i64, seq: u64, data: &str) {
        self.send(terminal_id, Event::Output { seq, data: data.to_string() });
    }

    /// The terminal's PTY is now `cols`×`rows`. Called in order with its output (see
    /// `TerminalOutput::in_order`).
    pub fn resize(&self, terminal_id: i64, cols: u16, rows: u16) {
        self.send(terminal_id, Event::Resize { cols, rows });
    }

    /// Queue a question for the terminal's screen; None if it isn't kept.
    fn ask<T>(
        &self,
        terminal_id: i64,
        event: impl FnOnce(Reply<T>) -> Event,
    ) -> Option<tokio::sync::oneshot::Receiver<Option<T>>> {
        let (reply, answer) = tokio::sync::oneshot::channel();
        self.send(terminal_id, event(reply)).then_some(answer)
    }

    async fn answer<T>(answer: Option<tokio::sync::oneshot::Receiver<Option<T>>>) -> Option<T> {
        answer?.await.ok().flatten()
    }

    /// The terminal's screen now, if it is kept. Its `seq` is that of the newest chunk in
    /// it, and every chunk up to that one has been broadcast: the request is queued under
    /// the lock that numbers, feeds and broadcasts output (`output`, the terminal's).
    pub async fn snapshot(&self, terminal_id: i64, output: &TerminalOutput) -> Option<ScreenSnapshot> {
        Self::answer(output.in_order(|| self.ask(terminal_id, Event::Snapshot))).await
    }

    /// The screen's size (cols, rows), if it is kept: the size a new shell starts at.
    pub async fn size(&self, terminal_id: i64) -> Option<(u16, u16)> {
        Self::answer(self.ask(terminal_id, Event::Size)).await
    }

    /// The commands marked on the screen, if it is kept.
    pub async fn commands(&self, terminal_id: i64) -> Option<ScreenCommands> {
        Self::answer(self.ask(terminal_id, Event::Commands)).await
    }

    /// The terminal's shell exited: save its screen.
    pub fn process_exited(&self, terminal_id: i64) {
        self.send(terminal_id, Event::Save(None));
    }

    /// The terminal was deleted.
    pub fn remove(&self, terminal_id: i64) {
        if let Some(entry) = self.terminals.lock().unwrap().remove(&terminal_id) {
            let _ = entry.events.send(Event::Stop);
        }
    }

    /// The project was deleted.
    pub fn remove_project(&self, project_id: i64) {
        self.terminals.lock().unwrap().retain(|_, entry| {
            let keep = entry.project_id != project_id;
            if !keep {
                let _ = entry.events.send(Event::Stop);
            }
            keep
        });
    }

    /// The project's saved screens were cleared: its screens start empty.
    pub fn clear_project(&self, project_id: i64) {
        for entry in self.terminals.lock().unwrap().values().filter(|e| e.project_id == project_id) {
            let _ = entry.events.send(Event::Clear);
        }
    }

    /// Save every screen that changed (the server is stopping), waiting up to `timeout`.
    pub async fn save_all(&self, timeout: Duration) {
        let answers: Vec<_> = {
            let terminals = self.terminals.lock().unwrap();
            terminals
                .values()
                .filter_map(|entry| {
                    let (reply, answer) = tokio::sync::oneshot::channel();
                    entry.events.send(Event::Save(Some(reply))).ok().map(|_| answer)
                })
                .collect()
        };
        let _ = tokio::time::timeout(timeout, futures::future::join_all(answers)).await;
    }
}

#[cfg(not(windows))]
mod worker {
    use super::vt::{Screen, VERSION};
    use super::{Event, ScreenCommands, ScreenSnapshot};
    use crate::db::queries;
    use sqlx::SqlitePool;
    use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
    use std::time::{Duration, Instant};
    use tracing::warn;

    /// Size of a screen with no recorded size (the PTY default, see `spawn_and_stream`).
    const DEFAULT_SIZE: (u16, u16) = (80, 30);
    /// Save after output has paused this long...
    const IDLE: Duration = Duration::from_secs(1);
    /// ...at most this often...
    const MIN_SAVE_INTERVAL: Duration = Duration::from_secs(5);
    /// ...or after this long of continuous output.
    const MAX_SAVE_INTERVAL: Duration = Duration::from_secs(30);

    pub(super) enum Seed {
        Snapshot { size: (u16, u16), data: Vec<u8> },
        /// The screen as text, saved by another libghostty-vt version.
        Text { size: (u16, u16), vt: String },
        Empty,
    }

    pub(super) struct Loaded {
        seed: Seed,
        scrollback: usize,
    }

    pub(super) async fn load_seed(pool: &SqlitePool, terminal_id: i64, project_id: i64) -> Loaded {
        let scrollback = queries::get_project(pool, project_id)
            .await
            .ok()
            .and_then(|p| p.scrollback)
            .filter(|&n| n > 0)
            .unwrap_or(10_000) as usize;
        let seed = match queries::get_terminal_screen(pool, terminal_id).await {
            Ok(Some(saved)) if saved.lib_version == VERSION => {
                Seed::Snapshot { size: (saved.cols, saved.rows), data: saved.snapshot }
            }
            Ok(Some(saved)) => match saved.vt {
                Some(vt) => Seed::Text { size: (saved.cols, saved.rows), vt },
                None => Seed::Empty,
            },
            Ok(None) => Seed::Empty,
            Err(e) => {
                warn!(terminal = terminal_id, error = %e, "Could not load the saved screen");
                Seed::Empty
            }
        };
        Loaded { seed, scrollback }
    }

    pub(super) fn start(pool: SqlitePool, terminal_id: i64, loaded: Loaded) -> Sender<Event> {
        let (events, receiver) = std::sync::mpsc::channel();
        let runtime = tokio::runtime::Handle::current();
        let spawned = std::thread::Builder::new()
            .name(format!("screen-{terminal_id}"))
            .spawn(move || Worker::new(pool, runtime, terminal_id, loaded).run(receiver));
        if let Err(e) = spawned {
            warn!(terminal = terminal_id, error = %e, "Could not start the screen thread");
        }
        events
    }

    struct Worker {
        pool: SqlitePool,
        runtime: tokio::runtime::Handle,
        terminal_id: i64,
        scrollback: usize,
        screen: Option<Screen>,
        /// Newest output chunk fed to the screen.
        seq: u64,
        /// Changed since it was last saved.
        dirty: bool,
        saved_at: Instant,
    }

    impl Worker {
        fn new(pool: SqlitePool, runtime: tokio::runtime::Handle, terminal_id: i64, loaded: Loaded) -> Self {
            let scrollback = loaded.scrollback;
            let screen = match loaded.seed {
                Seed::Snapshot { size, data } => Screen::decode(&data, scrollback)
                    .inspect_err(|e| warn!(terminal = terminal_id, error = %e, "Could not restore the saved screen"))
                    .ok()
                    .or_else(|| Screen::new(size.0, size.1, scrollback).ok()),
                Seed::Text { size, vt } => Screen::new(size.0, size.1, scrollback).ok().map(|mut screen| {
                    screen.write(vt.as_bytes());
                    screen
                }),
                Seed::Empty => Screen::new(DEFAULT_SIZE.0, DEFAULT_SIZE.1, scrollback).ok(),
            };
            if screen.is_none() {
                warn!(terminal = terminal_id, "Could not create a screen emulator");
            }
            Worker { pool, runtime, terminal_id, scrollback, screen, seq: 0, dirty: false, saved_at: Instant::now() }
        }

        fn run(mut self, events: Receiver<Event>) {
            loop {
                match events.recv_timeout(IDLE) {
                    Ok(Event::Output { seq, data }) => {
                        if let Some(screen) = &mut self.screen {
                            screen.write(data.as_bytes());
                        }
                        self.seq = seq;
                        self.dirty = true;
                        if self.saved_at.elapsed() >= MAX_SAVE_INTERVAL {
                            self.save();
                        }
                    }
                    Ok(Event::Resize { cols, rows }) => {
                        if let Some(screen) = &mut self.screen {
                            if screen.size() != (cols, rows) {
                                if let Err(e) = screen.resize(cols, rows) {
                                    warn!(terminal = self.terminal_id, error = %e, "Could not resize the screen");
                                }
                                self.dirty = true;
                            }
                        }
                    }
                    Ok(Event::Snapshot(reply)) => {
                        let _ = reply.send(self.snapshot());
                    }
                    Ok(Event::Size(reply)) => {
                        let _ = reply.send(self.screen.as_ref().map(Screen::size));
                    }
                    Ok(Event::Commands(reply)) => {
                        let commands = self.screen.as_ref().map(|screen| {
                            let (commands, total) = screen.commands();
                            ScreenCommands { total, commands }
                        });
                        let _ = reply.send(commands);
                    }
                    Ok(Event::Save(done)) => {
                        self.save();
                        if let Some(done) = done {
                            let _ = done.send(());
                        }
                    }
                    Ok(Event::Clear) => {
                        let (cols, rows) = self.screen.as_ref().map(Screen::size).unwrap_or(DEFAULT_SIZE);
                        self.screen = Screen::new(cols, rows, self.scrollback).ok();
                        self.dirty = false;
                        let (pool, id) = (self.pool.clone(), self.terminal_id);
                        let _ = self.runtime.block_on(queries::delete_terminal_screen(&pool, id));
                    }
                    Ok(Event::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {
                        if self.saved_at.elapsed() >= MIN_SAVE_INTERVAL {
                            self.save();
                        }
                    }
                }
            }
        }

        fn snapshot(&self) -> Option<ScreenSnapshot> {
            let screen = self.screen.as_ref()?;
            let (cols, rows) = screen.size();
            match screen.encode() {
                Ok(data) => Some(ScreenSnapshot { cols, rows, lib_version: VERSION, data, seq: self.seq }),
                Err(e) => {
                    warn!(terminal = self.terminal_id, error = %e, "Could not snapshot the screen");
                    None
                }
            }
        }

        fn save(&mut self) {
            if !self.dirty {
                return;
            }
            self.dirty = false;
            self.saved_at = Instant::now();
            let Some(snapshot) = self.snapshot() else { return };
            let vt = self.screen.as_ref().and_then(|screen| {
                screen.format(true).inspect_err(|e| warn!(terminal = self.terminal_id, error = %e, "Could not format the screen")).ok()
            });
            let saved = self.runtime.block_on(queries::save_terminal_screen(
                &self.pool,
                self.terminal_id,
                &queries::SavedScreen {
                    cols: snapshot.cols,
                    rows: snapshot.rows,
                    lib_version: snapshot.lib_version.to_string(),
                    snapshot: snapshot.data,
                    vt,
                },
            ));
            if let Err(e) = saved {
                warn!(terminal = self.terminal_id, error = %e, "Could not save the screen");
            }
        }
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;
    use crate::db::queries;
    use serde_json::json;

    /// Output numbering of a terminal with no PTY.
    fn quiet() -> TerminalOutput {
        TerminalOutput::default()
    }

    fn text(snapshot: &ScreenSnapshot) -> String {
        vt::Screen::decode(&snapshot.data, 1000).unwrap().format(false).unwrap()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn screens_follow_output_save_and_restore() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        crate::db::create_tables(&pool).await.unwrap();
        let project = queries::create_project(&pool, "p", "{}").await.unwrap();
        let t = queries::create_terminal_from_data(&pool, project, &json!({})).await.unwrap().id;
        let out = quiet();

        let screens = Screens::new(pool.clone());
        screens.ensure(t, project).await;
        screens.resize(t, 40, 10);
        screens.output(t, 6, "hello\r\n");
        screens.output(t, 7, "world\r\n");
        let snapshot = screens.snapshot(t, &out).await.unwrap();
        assert_eq!((snapshot.cols, snapshot.rows, snapshot.seq), (40, 10, 7));
        assert_eq!(snapshot.lib_version, vt::VERSION);
        let shown = text(&snapshot);
        assert!(shown.contains("hello") && shown.contains("world"), "{shown:?}");

        // Saved when the server stops; a new server restores it.
        screens.save_all(Duration::from_secs(5)).await;
        let saved = queries::get_terminal_screen(&pool, t).await.unwrap().unwrap();
        assert_eq!((saved.cols, saved.rows, saved.lib_version.as_str()), (40, 10, vt::VERSION));
        let restarted = Screens::new(pool.clone());
        restarted.ensure(t, project).await;
        let restored = restarted.snapshot(t, &out).await.unwrap();
        assert_eq!((restored.cols, restored.rows), (40, 10));
        assert_eq!(text(&restored), shown);

        // Clearing the project's saved screens empties them.
        restarted.clear_project(project);
        let cleared = restarted.snapshot(t, &out).await.unwrap();
        assert!(!text(&cleared).contains("hello"));
        assert!(queries::get_terminal_screen(&pool, t).await.unwrap().is_none());

        // Unknown terminals have no screen.
        assert!(restarted.snapshot(t + 100, &out).await.is_none());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn another_library_version_starts_from_the_saved_text() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        crate::db::create_tables(&pool).await.unwrap();
        let project = queries::create_project(&pool, "p", "{}").await.unwrap();
        let t = queries::create_terminal_from_data(&pool, project, &json!({})).await.unwrap().id;
        let out = quiet();
        let screens = Screens::new(pool.clone());
        screens.ensure(t, project).await;
        screens.resize(t, 40, 10);
        screens.output(t, 1, "\x1b[1mbold\x1b[0m and plain\r\n");
        screens.save_all(Duration::from_secs(5)).await;
        let shown = text(&screens.snapshot(t, &out).await.unwrap());

        // As if an older library version had saved it: its snapshot can't be read.
        sqlx::query("UPDATE terminal_screens SET lib_version = '0.0.1', snapshot = x'00'").execute(&pool).await.unwrap();
        let upgraded = Screens::new(pool.clone());
        upgraded.ensure(t, project).await;
        let restored = upgraded.snapshot(t, &out).await.unwrap();
        assert_eq!((restored.cols, restored.rows), (40, 10));
        assert_eq!(text(&restored), shown);
    }
}
