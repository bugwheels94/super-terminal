pub mod bus;
pub mod connection;
pub mod project;
pub mod shell_script;
pub mod terminal;

use std::sync::Arc;

use sqlx::SqlitePool;

use crate::bus::Bus;
use crate::pty::output::OutputLog;
use crate::pty::PtyMap;
use crate::remote::RemoteManager;
use crate::ws::broadcast::Broadcaster;

/// Shared application state passed to all route handlers.
#[derive(Clone)]
pub struct AppState {
    pub pool: SqlitePool,
    pub pty_map: PtyMap,
    pub broadcaster: Arc<Broadcaster>,
    pub remotes: Arc<RemoteManager>,
    pub output: Arc<OutputLog>,
    pub bus: Arc<Bus>,
    pub screens: Arc<crate::screen::Screens>,
}
