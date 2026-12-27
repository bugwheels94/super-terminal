//! Keeps one supervisor per active remote connection and tracks connection status.

use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::{anyhow, Result};
use portable_pty::{MasterPty, PtySize};
use serde::Serialize;
use serde_json::json;
use sqlx::SqlitePool;
use tokio::sync::{watch, Notify};
use tracing::{info, warn};

use super::http::host_for_url;
use super::spec::{ConnectionSpec, HttpSpec};
use super::state::{Connections, Reporter, StatusUpdate, Supervisor};
use crate::db::queries;
use crate::ws::broadcast::Broadcaster;
use crate::ws::protocol::WsBroadcast;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnState {
    Idle,
    Connecting,
    WaitingForLogin,
    Bootstrapping,
    Connected,
    Reconnecting,
    Offline,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionStatus {
    pub id: i64,
    pub state: ConnState,
    pub message: Option<String>,
    pub version: Option<String>,
    pub local_port: Option<u16>,
}

impl ConnectionStatus {
    pub(crate) fn idle(id: i64) -> Self {
        Self { id, state: ConnState::Idle, message: None, version: None, local_port: None }
    }
}

/// Where the pass-through connects for a connection.
#[derive(Debug, Clone)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub base_path: String,
    pub cookie: Option<String>,
}

impl Target {
    /// The local end of an SSH forward.
    pub fn local(port: u16) -> Self {
        Self { host: "127.0.0.1".into(), port, base_path: String::new(), cookie: None }
    }

    pub fn ws_url(&self) -> String {
        format!("ws://{}:{}{}/ws", host_for_url(&self.host), self.port, self.base_path)
    }
}

const LOGIN_BUFFER_LIMIT: usize = 128 * 1024;

/// The PTY that runs `ssh` for a connection, shown in the UI's login terminal.
#[derive(Default)]
pub struct LoginPty {
    buffer: Mutex<String>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    size: Mutex<Option<(u16, u16)>>,
}

impl LoginPty {
    pub(crate) fn size(&self) -> PtySize {
        let (cols, rows) = self.size.lock().unwrap().unwrap_or((120, 30));
        PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }
    }

    pub(crate) fn attach(&self, writer: Box<dyn Write + Send>, master: Box<dyn MasterPty + Send>) {
        *self.writer.lock().unwrap() = Some(writer);
        *self.master.lock().unwrap() = Some(master);
    }

    pub(crate) fn detach(&self) {
        self.writer.lock().unwrap().take();
        self.master.lock().unwrap().take();
    }

    pub(crate) fn last_line(&self) -> Option<String> {
        let buffer = self.buffer.lock().unwrap();
        strip_ansi(&buffer)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("ST_"))
            .last()
            .map(|l| l.chars().take(300).collect())
    }
}

/// Remove ANSI escape sequences (enough for status messages).
fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(&n) = chars.peek() {
                    chars.next();
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            } else {
                chars.next();
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

pub struct RemoteManager {
    pool: SqlitePool,
    broadcaster: Arc<Broadcaster>,
    /// All per-connection state, behind one lock (see `state`).
    state: Mutex<Connections>,
    next_instance: AtomicU64,
}

impl RemoteManager {
    pub fn new(pool: SqlitePool, broadcaster: Arc<Broadcaster>) -> Arc<Self> {
        Arc::new(Self {
            pool,
            broadcaster,
            state: Mutex::new(Connections::default()),
            next_instance: AtomicU64::new(1),
        })
    }

    fn state(&self) -> MutexGuard<'_, Connections> {
        self.state.lock().unwrap()
    }

    pub fn status(&self, id: i64) -> ConnectionStatus {
        self.state().status(id)
    }

    /// Record a status change and broadcast it. Broadcast while holding the lock, so
    /// clients see changes in the order they were made.
    pub(crate) fn report(&self, id: i64, from: Reporter, update: StatusUpdate) {
        let mut state = self.state();
        if let Some(status) = state.report(id, from, update) {
            info!(connection = id, state = ?status.state, message = ?status.message, "Connection status");
            self.broadcast("connection-status", json!(status));
        }
    }

    pub(crate) fn broadcast(&self, name: &str, data: serde_json::Value) {
        let msg = WsBroadcast::new(name, data);
        self.broadcaster.send_to_group("global", &msg.to_json());
    }

    pub fn is_running(&self, id: i64) -> bool {
        self.state().is_running(id)
    }

    /// Connect on behalf of the pass-through (a socket for the connection was opened),
    /// unless the user disconnected it or it gave up. Returns whether it is (now) running.
    pub async fn auto_connect(self: &Arc<Self>, id: i64) -> Result<bool> {
        if self.state().is_blocked(id) {
            return Ok(false);
        }
        self.start(id).await?;
        Ok(true)
    }

    /// Explicit connect (user action, settings change, reinstall): also re-enables
    /// automatic reconnects.
    /// When it is already running, a wait before the next attempt ends now.
    pub async fn connect(self: &Arc<Self>, id: i64) -> Result<ConnectionStatus> {
        {
            let mut state = self.state();
            state.unblock(id);
            // Only wakes a supervisor that is waiting; one mid-attempt carries on.
            if let Some(supervisor) = state.supervisor(id) {
                supervisor.wake.notify_waiters();
            }
        }
        self.start(id).await
    }

    /// Start the supervisor for a connection unless it is already running.
    async fn start(self: &Arc<Self>, id: i64) -> Result<ConnectionStatus> {
        if self.is_running(id) {
            return Ok(self.status(id));
        }
        let row = queries::get_connection(&self.pool, id)
            .await?
            .ok_or_else(|| anyhow!("Connection {id} not found"))?;
        let spec = match ConnectionSpec::try_from(&row) {
            Ok(spec) => spec,
            Err(e) => {
                // Invalid settings: show why instead of starting anything.
                self.report(id, Reporter::Manager, StatusUpdate::new(ConnState::Error).message(e.to_string()));
                return Ok(self.status(id));
            }
        };

        let instance = self.next_instance.fetch_add(1, Ordering::Relaxed);
        let (stop_tx, stop_rx) = watch::channel(false);
        let login = Arc::new(LoginPty::default());
        let target = Arc::new(Mutex::new(None));
        let wake = Arc::new(Notify::new());
        let supervisor =
            Supervisor { instance, stop: stop_tx, login: login.clone(), target: target.clone(), wake: wake.clone() };
        if self.state().start(id, supervisor).is_err() {
            return Ok(self.status(id)); // started concurrently
        }

        self.report(id, Reporter::Manager, StatusUpdate::new(ConnState::Connecting));
        let mgr = self.clone();
        tokio::spawn(async move {
            match spec {
                ConnectionSpec::Ssh(spec) => super::ssh::run(mgr.clone(), instance, id, spec, login, target, stop_rx, wake).await,
                ConnectionSpec::Http(spec) => run_http(mgr.clone(), instance, id, spec, target, stop_rx, wake).await,
            }
            mgr.state().supervisor_exited(id, instance);
        });
        Ok(self.status(id))
    }

    /// Stop a connection's supervisor (kills its ssh process). Remote terminals keep running.
    /// It stays disconnected until an explicit `connect`.
    pub fn disconnect(&self, id: i64) {
        let supervisor = self.state().disconnect(id);
        if let Some(supervisor) = supervisor {
            stop(supervisor);
        }
        self.report(id, Reporter::Manager, StatusUpdate::new(ConnState::Idle));
    }

    /// Reinstall super-terminal-headless on an SSH host (the install command from the
    /// README) and restart its server, by (re)connecting with a reinstalling bootstrap.
    pub async fn reinstall(self: &Arc<Self>, id: i64) -> Result<ConnectionStatus> {
        let row = queries::get_connection(&self.pool, id)
            .await?
            .ok_or_else(|| anyhow!("Connection {id} not found"))?;
        if !ConnectionSpec::try_from(&row)?.is_ssh() {
            anyhow::bail!("Reinstalling is only possible for SSH connections");
        }
        self.state().set_reinstall(id, true);
        if self.is_running(id) {
            self.disconnect(id);
        }
        self.connect(id).await
    }

    /// Whether the next bootstrap for this connection should reinstall.
    pub(crate) fn wants_reinstall(&self, id: i64) -> bool {
        self.state().wants_reinstall(id)
    }

    /// The reinstall ran (or failed on the remote); don't repeat it on reconnects.
    pub(crate) fn reinstall_done(&self, id: i64) {
        self.state().set_reinstall(id, false);
    }

    /// Apply changed settings: restart the connection if it was running.
    pub async fn restart_if_running(self: &Arc<Self>, id: i64) -> Result<()> {
        if self.is_running(id) {
            self.disconnect(id);
            self.connect(id).await?;
        }
        Ok(())
    }

    /// Forget a deleted connection (stopping it if it runs).
    pub fn forget(&self, id: i64) {
        let supervisor = self.state().forget(id);
        if let Some(supervisor) = supervisor {
            stop(supervisor);
        }
    }

    /// Whether another supervisor has taken over the connection (after a restart).
    pub(crate) fn replaced(&self, id: i64, instance: u64) -> bool {
        self.state().replaced(id, instance)
    }

    /// Where to connect the pass-through, if the connection is usable right now.
    pub fn target(&self, id: i64) -> Option<Target> {
        let target = self.state().supervisor(id)?.target.clone();
        let target = target.lock().unwrap().clone();
        target
    }

    /// Connections whose supervisor runs (connected or trying to).
    pub fn running_ids(&self) -> Vec<i64> {
        self.state().running_ids()
    }

    /// Retry every running connection now instead of after its current wait (e.g. the
    /// computer just woke up and the old ssh sessions are gone).
    pub fn reconnect_all(&self) {
        let state = self.state();
        for id in state.running_ids() {
            if let Some(supervisor) = state.supervisor(id) {
                supervisor.wake.notify_waiters();
            }
        }
    }

    fn login(&self, id: i64) -> Option<Arc<LoginPty>> {
        self.state().supervisor(id).map(|s| s.login.clone())
    }

    pub fn login_backlog(&self, id: i64) -> String {
        self.login(id).map(|l| l.buffer.lock().unwrap().clone()).unwrap_or_default()
    }

    /// Type into the login terminal. Fails when no ssh process is waiting for input, so
    /// the user isn't typing a password into nothing.
    pub fn login_input(&self, id: i64, data: &str) -> Result<()> {
        let login = self.login(id).ok_or_else(|| anyhow!("This connection is not running"))?;
        let mut writer = login.writer.lock().unwrap();
        let writer = writer.as_mut().ok_or_else(|| anyhow!("No login in progress"))?;
        writer.write_all(data.as_bytes()).and_then(|_| writer.flush())?;
        Ok(())
    }

    pub fn login_resize(&self, id: i64, cols: u16, rows: u16) {
        let Some(login) = self.login(id) else { return };
        *login.size.lock().unwrap() = Some((cols, rows));
        let master = login.master.lock().unwrap();
        if let Some(Err(e)) = master.as_ref().map(|m| m.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })) {
            warn!(connection = id, error = %e, "Could not resize the login terminal");
        }
    }

    /// Append ssh output to the login buffer and stream it to the UI.
    pub(crate) fn login_output(&self, id: i64, login: &LoginPty, data: &str) {
        {
            let mut buffer = login.buffer.lock().unwrap();
            buffer.push_str(data);
            if buffer.len() > LOGIN_BUFFER_LIMIT {
                let mut cut = buffer.len() - LOGIN_BUFFER_LIMIT / 2;
                while !buffer.is_char_boundary(cut) {
                    cut += 1;
                }
                buffer.drain(..cut);
            }
        }
        self.broadcast("ssh-login-data", json!({ "id": id, "data": data }));
    }

    /// Start a fresh login transcript (new ssh attempt).
    pub(crate) fn login_reset(&self, id: i64, login: &LoginPty) {
        login.buffer.lock().unwrap().clear();
        self.broadcast("ssh-login-data", json!({ "id": id, "data": "", "reset": true }));
    }

    /// The local forward port for an SSH connection (see `Connections::claim_port`).
    pub(crate) fn local_port_for(&self, id: i64, configured: Option<u16>) -> Result<u16> {
        self.state().claim_port(id, configured, None, port_is_free)
    }

    /// `busy` turned out to be held by another program: switch to a free port.
    pub(crate) fn repick_local_port(&self, id: i64, busy: u16) -> Result<u16> {
        self.state().claim_port(id, None, Some(busy), port_is_free)
    }

    pub fn shutdown(&self) {
        let ids = self.state().running_ids();
        for id in ids {
            self.disconnect(id);
        }
    }
}

fn stop(supervisor: Supervisor) {
    // Fails only if the supervisor already ended.
    let _ = supervisor.stop.send(true);
    supervisor.target.lock().unwrap().take();
}

pub(crate) fn port_is_free(port: u16) -> bool {
    std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
}

/// Wait for `duration` (or until woken), returning false if a stop was requested meanwhile.
pub(crate) async fn sleep_or_stop(duration: Duration, stop: &mut watch::Receiver<bool>, wake: &Notify) -> bool {
    if *stop.borrow() {
        return false;
    }
    tokio::select! {
        _ = tokio::time::sleep(duration) => !*stop.borrow(),
        _ = wake.notified() => !*stop.borrow(),
        _ = stop.changed() => false,
    }
}

/// HTTP connections: the pass-through always targets the server; this loop only
/// reports whether it answers.
async fn run_http(
    mgr: Arc<RemoteManager>,
    instance: u64,
    id: i64,
    spec: HttpSpec,
    target: Arc<Mutex<Option<Target>>>,
    mut stop: watch::Receiver<bool>,
    wake: Arc<Notify>,
) {
    let report = |update: StatusUpdate| mgr.report(id, Reporter::Supervisor(instance), update);
    let HttpSpec { target: server, token } = spec;
    let cookie = token.map(|token| format!("{}={token}", crate::auth::COOKIE));
    *target.lock().unwrap() = Some(Target {
        host: server.host.clone(),
        port: server.port,
        base_path: server.base_path.clone(),
        cookie: cookie.clone(),
    });
    report(StatusUpdate::new(ConnState::Connecting));
    loop {
        let timeout = Duration::from_secs(4);
        let (host, port, base) = (&server.host, server.port, server.base_path.as_str());
        let health = super::http::health_at(host, port, base, cookie.as_deref(), timeout).await;
        // /health needs no password; check the credentials separately so a wrong password
        // shows up here instead of as failing terminals.
        let accepted = match &health {
            Ok(_) => super::http::credentials_accepted(host, port, base, cookie.as_deref(), timeout).await.unwrap_or(true),
            Err(e) => {
                warn!(connection = id, error = %e, "HTTP connection unreachable");
                false
            }
        };
        report(http_status(health, accepted, cookie.is_some()));
        if !sleep_or_stop(Duration::from_secs(5), &mut stop, &wake).await {
            break;
        }
    }
    target.lock().unwrap().take();
}

/// Status of an HTTP connection from its health check and credentials check.
fn http_status(health: Result<super::http::Health>, accepted: bool, has_password: bool) -> StatusUpdate {
    match health {
        Err(e) => StatusUpdate::new(ConnState::Offline).message(format!("Not reachable: {e}")),
        Ok(h) if accepted => StatusUpdate::new(ConnState::Connected).version(h.version),
        Ok(h) => StatusUpdate::new(ConnState::Error).message(match (has_password, h.build) {
            (false, _) => "This server requires a password",
            // Releases before build info only take the plain password.
            (true, None) => "Password rejected; the server runs an older release, update it",
            (true, Some(_)) => "Wrong password",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::super::http::Health;
    use super::*;

    #[tokio::test]
    async fn waits_end_early_when_woken_or_stopped() {
        let (stop_tx, mut stop) = watch::channel(false);
        let wake = Arc::new(Notify::new());
        let started = std::time::Instant::now();
        let waker = wake.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(20)).await;
            waker.notify_waiters();
        });
        assert!(sleep_or_stop(Duration::from_secs(30), &mut stop, &wake).await);
        assert!(started.elapsed() < Duration::from_secs(5));

        // A wake with nobody waiting is not kept for a later wait.
        wake.notify_waiters();
        assert!(sleep_or_stop(Duration::from_millis(30), &mut stop, &wake).await);
        assert!(started.elapsed() >= Duration::from_millis(50));

        stop_tx.send(true).unwrap();
        assert!(!sleep_or_stop(Duration::from_secs(30), &mut stop, &wake).await);
    }

    fn health(build: Option<&str>) -> Result<Health> {
        Ok(Health { version: Some("1.0".into()), build: build.map(String::from), port: None, pid: None })
    }

    #[test]
    fn http_statuses() {
        let check = |h, accepted, pw| {
            let mut c = Connections::default();
            c.report(1, Reporter::Manager, http_status(h, accepted, pw)).unwrap()
        };
        let s = check(health(Some("b")), true, true);
        assert_eq!((s.state, s.version.as_deref()), (ConnState::Connected, Some("1.0")));
        assert_eq!(check(health(Some("b")), false, false).message.as_deref(), Some("This server requires a password"));
        assert_eq!(check(health(Some("b")), false, true).message.as_deref(), Some("Wrong password"));
        assert!(check(health(None), false, true).message.unwrap().contains("older release"));
        let s = check(Err(anyhow!("refused")), false, true);
        assert_eq!((s.state, s.message.as_deref()), (ConnState::Offline, Some("Not reachable: refused")));
    }
}
