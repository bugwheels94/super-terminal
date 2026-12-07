//! The remote manager's per-connection bookkeeping as plain data with transition
//! methods: no I/O, no async. The manager keeps one `Connections` behind one mutex, so
//! related changes (status, supervisor, port, blocked) are always made together, and
//! performs the effects (stopping a supervisor, broadcasting) itself.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Result};
use tokio::sync::watch;

use super::manager::{ConnState, ConnectionStatus, LoginPty, Target};

/// Local ports picked automatically for SSH forwards.
pub(crate) const AUTO_PORTS: std::ops::Range<u16> = 3880..4880;

pub(crate) struct Supervisor {
    pub instance: u64,
    pub stop: watch::Sender<bool>,
    pub login: Arc<LoginPty>,
    pub target: Arc<Mutex<Option<Target>>>,
    /// Ends a wait between attempts early (the user asked to reconnect now).
    pub wake: Arc<tokio::sync::Notify>,
}

#[derive(Default)]
struct Entry {
    status: Option<ConnectionStatus>,
    supervisor: Option<Supervisor>,
    /// Local forward port while an SSH supervisor runs (never shared between connections).
    local_port: Option<u16>,
    /// The user disconnected it or its supervisor gave up: no automatic connects.
    blocked: bool,
    /// The next bootstrap should reinstall the remote server.
    reinstall: bool,
}

/// Who reports a status. A supervisor's reports are ignored once it was replaced or
/// stopped, so a late report can't overwrite its successor's status.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Reporter {
    Manager,
    Supervisor(u64),
}

/// A status change. `version` and `local_port` left unset keep their previous values.
#[derive(Debug, Clone)]
pub(crate) struct StatusUpdate {
    state: ConnState,
    message: Option<String>,
    version: Option<String>,
    local_port: Option<u16>,
}

impl StatusUpdate {
    pub fn new(state: ConnState) -> Self {
        Self { state, message: None, version: None, local_port: None }
    }

    pub fn message(self, message: impl Into<String>) -> Self {
        self.message_opt(Some(message.into()))
    }

    pub fn message_opt(mut self, message: Option<String>) -> Self {
        self.message = message;
        self
    }

    pub fn version(mut self, version: Option<String>) -> Self {
        self.version = version;
        self
    }

    pub fn port(mut self, port: u16) -> Self {
        self.local_port = Some(port);
        self
    }
}

#[derive(Default)]
pub(crate) struct Connections {
    entries: HashMap<i64, Entry>,
}

impl Connections {
    fn entry(&mut self, id: i64) -> &mut Entry {
        self.entries.entry(id).or_default()
    }

    pub fn status(&self, id: i64) -> ConnectionStatus {
        self.entries
            .get(&id)
            .and_then(|e| e.status.clone())
            .unwrap_or_else(|| ConnectionStatus::idle(id))
    }

    /// Apply a status report. Returns the new status if it changed (to broadcast).
    pub fn report(&mut self, id: i64, from: Reporter, update: StatusUpdate) -> Option<ConnectionStatus> {
        if let Reporter::Supervisor(instance) = from {
            if self.entries.get(&id).and_then(|e| e.supervisor.as_ref()).map(|s| s.instance) != Some(instance) {
                return None;
            }
        }
        let entry = self.entry(id);
        let previous = entry.status.clone();
        let status = ConnectionStatus {
            id,
            state: update.state,
            message: update.message,
            version: update.version.or_else(|| previous.as_ref().and_then(|p| p.version.clone())),
            local_port: update.local_port.or_else(|| previous.as_ref().and_then(|p| p.local_port)),
        };
        if previous.as_ref() == Some(&status) {
            return None;
        }
        entry.status = Some(status.clone());
        Some(status)
    }

    pub fn is_running(&self, id: i64) -> bool {
        self.entries.get(&id).is_some_and(|e| e.supervisor.is_some())
    }

    pub fn is_blocked(&self, id: i64) -> bool {
        self.entries.get(&id).is_some_and(|e| e.blocked)
    }

    /// An explicit connect: automatic reconnects are allowed again.
    pub fn unblock(&mut self, id: i64) {
        self.entry(id).blocked = false;
    }

    /// Register a supervisor; gives it back if one is already running.
    pub fn start(&mut self, id: i64, supervisor: Supervisor) -> std::result::Result<(), Supervisor> {
        let entry = self.entry(id);
        if entry.supervisor.is_some() {
            return Err(supervisor);
        }
        entry.supervisor = Some(supervisor);
        Ok(())
    }

    /// User disconnect: returns the supervisor to stop. Stays disconnected (no automatic
    /// connects) until `unblock`; the local port is released.
    pub fn disconnect(&mut self, id: i64) -> Option<Supervisor> {
        let entry = self.entry(id);
        entry.blocked = true;
        entry.local_port = None;
        entry.supervisor.take()
    }

    /// A supervisor ended. If it is still the registered one it stopped by itself (gave
    /// up, fatal error, login timeout): block automatic reconnects.
    pub fn supervisor_exited(&mut self, id: i64, instance: u64) {
        let Some(entry) = self.entries.get_mut(&id) else { return };
        if entry.supervisor.as_ref().map(|s| s.instance) == Some(instance) {
            entry.supervisor = None;
            entry.local_port = None;
            entry.blocked = true;
        }
    }

    /// A deleted connection: drop everything; returns the supervisor to stop.
    pub fn forget(&mut self, id: i64) -> Option<Supervisor> {
        self.entries.remove(&id).and_then(|e| e.supervisor)
    }

    /// Whether another supervisor took over (after a restart).
    pub fn replaced(&self, id: i64, instance: u64) -> bool {
        self.supervisor(id).is_some_and(|s| s.instance != instance)
    }

    pub fn supervisor(&self, id: i64) -> Option<&Supervisor> {
        self.entries.get(&id).and_then(|e| e.supervisor.as_ref())
    }

    pub fn running_ids(&self) -> Vec<i64> {
        self.entries.iter().filter(|(_, e)| e.supervisor.is_some()).map(|(id, _)| *id).collect()
    }

    pub fn set_reinstall(&mut self, id: i64, reinstall: bool) {
        self.entry(id).reinstall = reinstall;
    }

    pub fn wants_reinstall(&self, id: i64) -> bool {
        self.entries.get(&id).is_some_and(|e| e.reinstall)
    }

    /// Choose the local forward port: `preferred` (configured, or what this connection
    /// already has) unless another connection holds it or it is `avoid` (found busy),
    /// else the first free automatic port.
    pub fn claim_port(
        &mut self,
        id: i64,
        preferred: Option<u16>,
        avoid: Option<u16>,
        is_free: impl Fn(u16) -> bool,
    ) -> Result<u16> {
        let mut taken: HashSet<u16> = self
            .entries
            .iter()
            .filter(|(other, _)| **other != id)
            .filter_map(|(_, e)| e.local_port)
            .collect();
        taken.extend(avoid);
        let current = self.entries.get(&id).and_then(|e| e.local_port);
        let port = preferred
            .or(current)
            .filter(|p| !taken.contains(p))
            .or_else(|| AUTO_PORTS.clone().find(|p| !taken.contains(p) && is_free(*p)))
            .ok_or_else(|| anyhow!("No free local port found between {} and {}", AUTO_PORTS.start, AUTO_PORTS.end - 1))?;
        self.entry(id).local_port = Some(port);
        Ok(port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supervisor(instance: u64) -> Supervisor {
        Supervisor {
            instance,
            wake: Default::default(),
            stop: watch::channel(false).0,
            login: Arc::new(LoginPty::default()),
            target: Arc::new(Mutex::new(None)),
        }
    }

    #[test]
    fn stale_supervisor_reports_are_ignored() {
        let mut c = Connections::default();
        assert!(c.start(1, supervisor(1)).is_ok());
        assert!(c.report(1, Reporter::Supervisor(1), StatusUpdate::new(ConnState::Connected)).is_some());
        c.disconnect(1);
        c.unblock(1);
        assert!(c.start(1, supervisor(2)).is_ok());
        assert!(c.report(1, Reporter::Supervisor(1), StatusUpdate::new(ConnState::Error)).is_none());
        assert!(c.report(1, Reporter::Supervisor(2), StatusUpdate::new(ConnState::Connecting)).is_some());
        assert_eq!(c.status(1).state, ConnState::Connecting);
        assert!(c.replaced(1, 1) && !c.replaced(1, 2));
    }

    #[test]
    fn unchanged_status_is_not_rebroadcast_but_port_changes_are() {
        let mut c = Connections::default();
        let connecting = || StatusUpdate::new(ConnState::Connecting);
        assert!(c.report(1, Reporter::Manager, connecting().port(3880)).is_some());
        assert!(c.report(1, Reporter::Manager, connecting()).is_none(), "port kept, nothing changed");
        assert_eq!(c.report(1, Reporter::Manager, connecting().port(3881)).unwrap().local_port, Some(3881));
        let s = c.report(1, Reporter::Manager, StatusUpdate::new(ConnState::Connected).version(Some("1.0".into()))).unwrap();
        assert_eq!((s.version.as_deref(), s.local_port), (Some("1.0"), Some(3881)));
    }

    #[test]
    fn exiting_by_itself_blocks_until_an_explicit_connect() {
        let mut c = Connections::default();
        c.start(1, supervisor(7)).ok();
        c.supervisor_exited(1, 6); // not the current one: ignored
        assert!(c.is_running(1) && !c.is_blocked(1));
        c.supervisor_exited(1, 7);
        assert!(!c.is_running(1) && c.is_blocked(1));
        c.unblock(1);
        assert!(!c.is_blocked(1));
        // A user disconnect blocks too and hands back the supervisor to stop.
        c.start(1, supervisor(8)).ok();
        assert_eq!(c.disconnect(1).map(|s| s.instance), Some(8));
        assert!(c.is_blocked(1));
    }

    #[test]
    fn ports_are_never_shared() {
        let mut c = Connections::default();
        let free = |_| true;
        assert_eq!(c.claim_port(1, Some(4000), None, free).unwrap(), 4000);
        assert_eq!(c.claim_port(2, Some(4000), None, free).unwrap(), 3880, "held by 1");
        assert_eq!(c.claim_port(2, None, None, free).unwrap(), 3880, "keeps its port");
        assert_eq!(c.claim_port(1, Some(4000), Some(4000), free).unwrap(), 3881, "4000 busy: next free");
        assert_eq!(c.claim_port(3, None, None, |p| p != 3882).unwrap(), 3883, "skips busy and held");
        c.disconnect(1);
        assert_eq!(c.claim_port(4, None, None, free).unwrap(), 3881, "released on disconnect");
    }

    #[test]
    fn forget_drops_everything() {
        let mut c = Connections::default();
        c.start(1, supervisor(1)).ok();
        c.set_reinstall(1, true);
        c.report(1, Reporter::Manager, StatusUpdate::new(ConnState::Connected));
        assert!(c.forget(1).is_some());
        assert!(!c.wants_reinstall(1) && !c.is_running(1));
        assert_eq!(c.status(1).state, ConnState::Idle);
    }
}
