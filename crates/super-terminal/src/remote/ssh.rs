//! SSH connections: one `ssh -L` process per host, run inside a PTY so any login
//! method works (SSO, 2FA, host-key prompts, passwords) through the UI's login
//! terminal. The same session runs the bootstrap script (install/start the remote
//! server), so the user logs in once. A health check through the forward restarts
//! the ssh process when the remote stops answering.

use std::io::Read;
use std::sync::{Arc, Mutex};

use std::time::{Duration, Instant};

use anyhow::Result;
use portable_pty::{native_pty_system, Child, CommandBuilder};
use tokio::sync::{mpsc, watch};
use tracing::{info, warn};

use super::bootstrap::{self, Line};
use super::manager::{port_is_free, sleep_or_stop, ConnState, LoginPty, RemoteManager, Target};
use super::state::{Reporter, StatusUpdate};
use super::spec::SshSpec;

const BACKOFF_SECS: [u64; 5] = [1, 2, 5, 10, 30];
/// Give up after this many consecutive attempts that never got the remote server up.
const MAX_FAILED_ATTEMPTS: u32 = 5;
/// Ask the user to look at the login terminal if nothing happened for this long.
/// A session that lasted this long counts as healthy: reconnect immediately when it drops.
const STABLE_SESSION: Duration = Duration::from_secs(60);
const LOGIN_HINT_AFTER: Duration = Duration::from_secs(6);
const LOGIN_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const HEALTH_INTERVAL: Duration = Duration::from_secs(5);
const HEALTH_TIMEOUT: Duration = Duration::from_secs(3);
const HEALTH_FAILURES_BEFORE_RECONNECT: u32 = 3;

/// Output that means ssh (or something it runs) is asking the user for input.
const PROMPT_HINTS: [&str; 7] = [
    "password:",
    "passphrase",
    "(yes/no",
    "verification code",
    "one-time",
    "https://",
    "duo",
];

/// A running `ssh` process. Dropping it kills ssh and detaches the login terminal, so
/// no exit path can leak a process or leave the UI typing into a dead PTY.
struct Session {
    child: Box<dyn Child + Send + Sync>,
    output: mpsc::UnboundedReceiver<String>,
    login: Arc<LoginPty>,
}

impl Drop for Session {
    fn drop(&mut self) {
        // Errors mean it already exited.
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.login.detach();
    }
}

enum Ready {
    Ok { port: u16, version: Option<String>, build: Option<String> },
    Failed(String),
    /// The remote reported a problem that retrying won't fix (e.g. auto-install off).
    Fatal(String),
    LoginTimeout,
    Stopped,
}

enum Ended {
    Stopped,
    Lost(String),
}

/// How one connection attempt ended.
#[derive(Debug, PartialEq)]
enum Attempt {
    /// Was connected, then the connection dropped after `lasted`.
    Lost { reason: String, lasted: Duration },
    /// The remote server started but didn't answer through the tunnel.
    Unhealthy,
    Failed(String),
    Fatal(String),
    LoginTimeout,
    Stopped,
}

#[derive(Debug, PartialEq)]
enum Next {
    Retry { after: Duration, message: String },
    Stop { error: Option<String> },
}

/// The retry policy. `failures` counts consecutive attempts that never got the remote
/// server up (reset by a healthy connect). A session that stayed up for
/// `STABLE_SESSION` reconnects right away; one that keeps dropping soon after connecting
/// backs off and eventually gives up (each attempt may ask for a login).
fn next_step(failures: &mut u32, attempt: Attempt) -> Next {
    let mut fail = |message: String| {
        *failures += 1;
        if *failures >= MAX_FAILED_ATTEMPTS {
            Next::Stop { error: Some(format!("Gave up after {failures} attempts. {message}").trim().to_string()) }
        } else {
            Next::Retry { after: backoff(*failures), message }
        }
    };
    match attempt {
        Attempt::Stopped => Next::Stop { error: None },
        Attempt::Fatal(message) => Next::Stop { error: Some(message) },
        Attempt::LoginTimeout => Next::Stop { error: Some("Login was not completed".into()) },
        Attempt::Lost { reason, lasted } if lasted >= STABLE_SESSION => {
            *failures = 0;
            Next::Retry { after: Duration::ZERO, message: reason }
        }
        Attempt::Lost { reason, .. } => fail(reason),
        Attempt::Unhealthy => fail("The remote server did not answer through the tunnel".into()),
        Attempt::Failed(message) => fail(message),
    }
}

/// What ssh's output means while connecting: a login prompt, bootstrap stages, the
/// bootstrap's result or error. Fed with output and elapsed time; no I/O.
#[derive(Default)]
struct LoginWatch {
    line: String,
    bootstrapping: bool,
    asked_for_login: bool,
    /// Whether ssh printed anything yet; with no output there is nothing to log in to
    /// (still connecting, or an SSO flow running in the browser).
    saw_output: bool,
}

#[derive(Debug, PartialEq)]
enum Seen {
    LoginPrompt,
    Stage(String),
    Result { port: u16, version: Option<String>, build: Option<String> },
    Error(String),
}

impl LoginWatch {
    fn feed(&mut self, chunk: &str, default_port: u16) -> Vec<Seen> {
        let mut seen = Vec::new();
        if !chunk.trim().is_empty() {
            self.saw_output = true;
        }
        if !self.bootstrapping && !self.asked_for_login {
            let lower = chunk.to_lowercase();
            if PROMPT_HINTS.iter().any(|h| lower.contains(h)) {
                self.asked_for_login = true;
                seen.push(Seen::LoginPrompt);
            }
        }
        self.line.push_str(chunk);
        while let Some(pos) = self.line.find('\n') {
            let current: String = self.line.drain(..=pos).collect();
            match bootstrap::parse_line(&current, default_port) {
                Some(Line::Result { port, version, build }) => {
                    seen.push(Seen::Result { port, version, build });
                    return seen;
                }
                Some(Line::Error(message)) => {
                    seen.push(Seen::Error(message));
                    return seen;
                }
                Some(Line::Stage(stage)) => {
                    self.bootstrapping = true;
                    seen.push(Seen::Stage(stage));
                }
                None => {}
            }
        }
        if self.line.len() > 16 * 1024 {
            self.line.clear();
        }
        seen
    }

    /// Output, then quiet for a while: probably waiting for the user.
    fn tick(&mut self, elapsed: Duration) -> Option<Seen> {
        let waiting = !self.bootstrapping && !self.asked_for_login && self.saw_output && elapsed > LOGIN_HINT_AFTER;
        if waiting {
            self.asked_for_login = true;
        }
        waiting.then_some(Seen::LoginPrompt)
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn run(
    mgr: Arc<RemoteManager>,
    instance: u64,
    id: i64,
    spec: SshSpec,
    login: Arc<LoginPty>,
    target: Arc<Mutex<Option<Target>>>,
    mut stop: watch::Receiver<bool>,
    wake: Arc<tokio::sync::Notify>,
) {
    let report = |update: StatusUpdate| mgr.report(id, Reporter::Supervisor(instance), update);

    let mut local_port = match mgr.local_port_for(id, spec.local_port) {
        Ok(p) => p,
        Err(e) => {
            report(StatusUpdate::new(ConnState::Error).message(e.to_string()));
            return;
        }
    };
    let mut remote_port = spec.remote_port;
    let mut retargeted = false;
    let mut failures: u32 = 0;
    let mut ever_connected = false;
    // Shown once connected when the local port had to change.
    let mut port_note: Option<String> = None;

    loop {
        if *stop.borrow() {
            break;
        }
        let state = if ever_connected { ConnState::Reconnecting } else { ConnState::Connecting };
        report(StatusUpdate::new(state).port(local_port));

        if !ensure_local_port(&spec, local_port, remote_port).await {
            match mgr.repick_local_port(id, local_port) {
                Ok(port) => {
                    info!(connection = id, busy = local_port, port, "Local port in use, picked another");
                    port_note = Some(format!("Local port {local_port} was in use; forwarding {port} instead"));
                    local_port = port;
                    report(StatusUpdate::new(state).port(local_port));
                }
                Err(e) => {
                    report(StatusUpdate::new(ConnState::Error).message(e.to_string()));
                    break;
                }
            }
        }

        mgr.login_reset(id, &login);
        let reinstall = mgr.wants_reinstall(id);
        let mut session = match spawn(&spec, id, local_port, remote_port, reinstall, &login) {
            Ok(s) => s,
            Err(e) => {
                report(StatusUpdate::new(ConnState::Error).message(format!("Could not start ssh: {e}")));
                break;
            }
        };

        let ready = wait_ready(&mgr, instance, id, &mut session, remote_port, &mut stop).await;
        if reinstall && matches!(ready, Ready::Ok { .. } | Ready::Fatal(_)) {
            mgr.reinstall_done(id);
        }
        let attempt = match ready {
            Ready::Ok { port, .. } if port != remote_port && !retargeted => {
                // The remote server already runs on another port: forward to that one.
                info!(connection = id, port, "Remote server runs on a different port, re-forwarding");
                drop(session);
                cancel_forward(&spec, local_port, remote_port).await;
                remote_port = port;
                retargeted = true;
                continue;
            }
            Ready::Ok { version, build, .. } => {
                if wait_healthy(local_port, Duration::from_secs(15)).await {
                    failures = 0;
                    ever_connected = true;
                    *target.lock().unwrap() = Some(Target::local(local_port));
                    let (version, note) = describe_remote_build(version, build);
                    let note = match (note, &port_note) {
                        (Some(n), Some(p)) => Some(format!("{n}. {p}")),
                        (n, p) => n.or_else(|| p.clone()),
                    };
                    report(StatusUpdate::new(ConnState::Connected).message_opt(note).version(version).port(local_port));
                    let connected_at = Instant::now();
                    let ended = monitor(&mgr, id, &mut session, local_port, &mut stop).await;
                    target.lock().unwrap().take();
                    match ended {
                        Ended::Stopped => Attempt::Stopped,
                        Ended::Lost(reason) => {
                            warn!(connection = id, %reason, "Remote connection lost, reconnecting");
                            Attempt::Lost { reason, lasted: connected_at.elapsed() }
                        }
                    }
                } else {
                    Attempt::Unhealthy
                }
            }
            Ready::Failed(message) => Attempt::Failed(message),
            Ready::Fatal(message) => Attempt::Fatal(message),
            Ready::LoginTimeout => Attempt::LoginTimeout,
            Ready::Stopped => Attempt::Stopped,
        };
        drop(session);

        match next_step(&mut failures, attempt) {
            Next::Stop { error } => {
                if let Some(error) = error {
                    report(StatusUpdate::new(ConnState::Error).message(error));
                }
                break;
            }
            Next::Retry { after, message } => {
                report(StatusUpdate::new(ConnState::Reconnecting).message(message));
                if !after.is_zero() && !sleep_or_stop(after, &mut stop, &wake).await {
                    break;
                }
            }
        }
    }
    target.lock().unwrap().take();
    login.detach();
    // If ssh went through a shared connection (ControlMaster), the forward belongs to
    // that connection and outlives our ssh process: release the port. Not when a new
    // supervisor already took over (settings change, reinstall): it likely uses the same
    // port and forward, which cancelling would break.
    if !mgr.replaced(id, instance) {
        cancel_forward(&spec, local_port, remote_port).await;
    }
}

/// "1.2.3 (abc123)" plus a note when the remote is not this app's build (the bootstrap
/// reinstalls on mismatch; a note remains when no release matches, e.g. dev builds).
fn describe_remote_build(version: Option<String>, build: Option<String>) -> (Option<String>, Option<String>) {
    let own = crate::BUILD_HASH;
    let note = match build.as_deref() {
        Some(b) if b == own || own == "unknown" => None,
        Some(b) => Some(format!("Remote is build {b}, this app is build {own}")),
        None => Some("Remote runs an older release without build information".to_string()),
    };
    let version = match (version, build) {
        (Some(v), Some(b)) => Some(format!("{v} ({b})")),
        (v, _) => v,
    };
    (version, note)
}

fn backoff(attempt: u32) -> Duration {
    let i = (attempt.saturating_sub(1) as usize).min(BACKOFF_SECS.len() - 1);
    Duration::from_secs(BACKOFF_SECS[i])
}

fn ssh_command(spec: &SshSpec, local_port: u16, remote_port: u16, reinstall: bool) -> CommandBuilder {
    // SUPER_TERMINAL_SSH can point at a specific ssh binary/wrapper.
    let mut cmd = CommandBuilder::new(ssh_program());
    // ExitOnForwardFailure=no: forwards from the user's ssh config (LocalForward) may
    // fail, e.g. on this app's own port; that must not kill the connection. Whether our
    // forward works is verified by the health check through it.
    cmd.args(["-tt", "-o", "ExitOnForwardFailure=no", "-o", "ServerAliveInterval=15"]);
    cmd.args(["-o", "ServerAliveCountMax=3", "-o", "EscapeChar=none", "-o", "ConnectTimeout=30"]);
    cmd.arg("-L");
    cmd.arg(format!("127.0.0.1:{local_port}:127.0.0.1:{remote_port}"));
    if let Some(user) = &spec.user {
        cmd.args(["-l", user.as_str()]);
    }
    if let Some(port) = spec.ssh_port {
        cmd.args(["-p", &port.to_string()]);
    }
    cmd.arg("--");
    cmd.arg(spec.host.as_str());
    cmd.arg(bootstrap::remote_command(remote_port, spec.auto_install, reinstall));

    cmd.env("TERM", "xterm-256color");
    cmd.env("PATH", super::env::ssh_path());
    if let Some(home) = dirs::home_dir() {
        cmd.cwd(home);
    }
    cmd
}

fn ssh_program() -> String {
    std::env::var("SUPER_TERMINAL_SSH").unwrap_or_else(|_| "ssh".into())
}

/// Whether the local forward port can be used. A port still held by this connection's
/// earlier forward on a shared ssh connection is released first. Anything else on it
/// (another program, another connection's forward, this app) means: pick another port.
/// Never reuse whatever answers there: it may be a different remote.
async fn ensure_local_port(spec: &SshSpec, local_port: u16, remote_port: u16) -> bool {
    if port_is_free(local_port) {
        return true;
    }
    cancel_forward(spec, local_port, remote_port).await;
    port_is_free(local_port)
}

/// `ssh -O cancel -L ...`: remove our forward from a shared (ControlMaster) connection.
/// Does nothing when there is no shared connection.
async fn cancel_forward(spec: &SshSpec, local_port: u16, remote_port: u16) {
    let host = spec.host.as_str().to_string();
    let user = spec.user.as_ref().map(|u| u.as_str().to_string());
    let port = spec.ssh_port;
    let _ = tokio::task::spawn_blocking(move || {
        use std::process::{Command, Stdio};
        let mut cmd = Command::new(ssh_program());
        cmd.args(["-O", "cancel", "-o", "BatchMode=yes", "-L"])
            .arg(format!("127.0.0.1:{local_port}:127.0.0.1:{remote_port}"));
        if let Some(user) = &user {
            cmd.args(["-l", user.as_str()]);
        }
        if let Some(port) = port {
            cmd.args(["-p", &port.to_string()]);
        }
        cmd.arg("--")
            .arg(&host)
            .env("PATH", super::env::ssh_path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut child = match cmd.spawn() {
            Ok(child) => child,
            Err(e) => {
                warn!(error = %e, "Could not run ssh -O cancel");
                return;
            }
        };
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
    })
    .await;
}

fn spawn(
    spec: &SshSpec,
    id: i64,
    local_port: u16,
    remote_port: u16,
    reinstall: bool,
    login: &Arc<LoginPty>,
) -> Result<Session> {
    let cmd = ssh_command(spec, local_port, remote_port, reinstall);
    let pair = native_pty_system().openpty(login.size())?;
    let child = pair.slave.spawn_command(cmd)?;
    drop(pair.slave);
    let mut reader = pair.master.try_clone_reader()?;
    let writer = pair.master.take_writer()?;
    login.attach(writer, pair.master);
    info!(connection = id, local_port, remote_port, "Spawned ssh");

    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        let mut pending: Vec<u8> = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    let text = crate::utf8::take_utf8(&mut pending);
                    if !text.is_empty() && tx.send(text).is_err() {
                        break;
                    }
                }
            }
        }
        if !pending.is_empty() {
            let _ = tx.send(String::from_utf8_lossy(&pending).to_string());
        }
    });

    Ok(Session { child, output: rx, login: login.clone() })
}

async fn wait_ready(
    mgr: &Arc<RemoteManager>,
    instance: u64,
    id: i64,
    session: &mut Session,
    remote_port: u16,
    stop: &mut watch::Receiver<bool>,
) -> Ready {
    let report = |update: StatusUpdate| mgr.report(id, Reporter::Supervisor(instance), update);
    let started = Instant::now();
    let mut watch = LoginWatch::default();
    let mut tick = tokio::time::interval(Duration::from_millis(500));

    loop {
        tokio::select! {
            chunk = session.output.recv() => {
                let Some(chunk) = chunk else {
                    let detail = session.login.last_line().unwrap_or_else(|| "ssh exited".into());
                    return Ready::Failed(detail);
                };
                mgr.login_output(id, &session.login, &chunk);
                for seen in watch.feed(&chunk, remote_port) {
                    match seen {
                        Seen::LoginPrompt => report(StatusUpdate::new(ConnState::WaitingForLogin)),
                        Seen::Stage(stage) => report(StatusUpdate::new(ConnState::Bootstrapping).message(stage)),
                        Seen::Result { port, version, build } => return Ready::Ok { port, version, build },
                        Seen::Error(message) => return Ready::Fatal(message),
                    }
                }
            }
            _ = tick.tick() => {
                if watch.tick(started.elapsed()).is_some() {
                    report(StatusUpdate::new(ConnState::WaitingForLogin));
                }
                if started.elapsed() > LOGIN_TIMEOUT {
                    return Ready::LoginTimeout;
                }
            }
            _ = stop.changed() => return Ready::Stopped,
        }
        if *stop.borrow() {
            return Ready::Stopped;
        }
    }
}

async fn wait_healthy(local_port: u16, within: Duration) -> bool {
    let deadline = Instant::now() + within;
    while Instant::now() < deadline {
        if super::http::health("127.0.0.1", local_port, None, HEALTH_TIMEOUT).await.is_ok() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    false
}

async fn monitor(
    mgr: &Arc<RemoteManager>,
    id: i64,
    session: &mut Session,
    local_port: u16,
    stop: &mut watch::Receiver<bool>,
) -> Ended {
    let mut failures = 0;
    let mut tick = tokio::time::interval(HEALTH_INTERVAL);
    tick.tick().await;
    loop {
        tokio::select! {
            chunk = session.output.recv() => match chunk {
                Some(chunk) => mgr.login_output(id, &session.login, &chunk),
                None => {
                    let detail = session.login.last_line().unwrap_or_default();
                    return Ended::Lost(format!("SSH connection closed. {detail}").trim().to_string());
                }
            },
            _ = tick.tick() => {
                if super::http::health("127.0.0.1", local_port, None, HEALTH_TIMEOUT).await.is_ok() {
                    failures = 0;
                } else {
                    failures += 1;
                    if failures >= HEALTH_FAILURES_BEFORE_RECONNECT {
                        return Ended::Lost("The remote server stopped answering".into());
                    }
                }
            }
            _ = stop.changed() => return Ended::Stopped,
        }
        if *stop.borrow() {
            return Ended::Stopped;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_split_across_reads() {
        let bytes = "héllo".as_bytes();
        let mut pending = bytes[..2].to_vec(); // 'h' + first byte of 'é'
        assert_eq!(crate::utf8::take_utf8(&mut pending), "h");
        pending.extend_from_slice(&bytes[2..]);
        assert_eq!(crate::utf8::take_utf8(&mut pending), "éllo");
        assert!(pending.is_empty());
    }

    #[test]
    fn backoff_grows_and_caps() {
        assert_eq!(backoff(1), Duration::from_secs(1));
        assert_eq!(backoff(3), Duration::from_secs(5));
        assert_eq!(backoff(50), Duration::from_secs(30));
    }

    #[test]
    fn retry_policy() {
        let mut failures = 0;
        let short = |reason: &str| Attempt::Lost { reason: reason.into(), lasted: Duration::from_secs(2) };
        assert_eq!(
            next_step(&mut failures, Attempt::Failed("no route".into())),
            Next::Retry { after: Duration::from_secs(1), message: "no route".into() }
        );
        assert_eq!(next_step(&mut failures, short("dropped")), Next::Retry { after: Duration::from_secs(2), message: "dropped".into() });
        // A long session reconnects at once and forgets earlier failures.
        let stable = Attempt::Lost { reason: "dropped".into(), lasted: STABLE_SESSION };
        assert_eq!(next_step(&mut failures, stable), Next::Retry { after: Duration::ZERO, message: "dropped".into() });
        assert_eq!(failures, 0);
        // Keeps failing: gives up after MAX_FAILED_ATTEMPTS.
        for _ in 1..MAX_FAILED_ATTEMPTS {
            assert!(matches!(next_step(&mut failures, Attempt::Unhealthy), Next::Retry { .. }));
        }
        let Next::Stop { error: Some(error) } = next_step(&mut failures, Attempt::Unhealthy) else { panic!() };
        assert!(error.starts_with("Gave up after 5 attempts. The remote server did not answer"));
        // Final outcomes.
        assert_eq!(next_step(&mut 0, Attempt::Stopped), Next::Stop { error: None });
        assert_eq!(next_step(&mut 0, Attempt::Fatal("off".into())), Next::Stop { error: Some("off".into()) });
        assert_eq!(next_step(&mut 0, Attempt::LoginTimeout), Next::Stop { error: Some("Login was not completed".into()) });
    }

    #[test]
    fn login_watch_reads_ssh_output() {
        let mut w = LoginWatch::default();
        assert_eq!(w.feed("Connecting...\r\n", 3879), vec![]);
        assert_eq!(w.feed("me@box's password: ", 3879), vec![Seen::LoginPrompt]);
        assert_eq!(w.feed("Password: ", 3879), vec![], "asks only once");
        // Split across chunks.
        assert_eq!(w.feed("\r\nST_STAGE Start", 3879), vec![]);
        assert_eq!(w.feed("ing\nST_RESULT {\"port\":4000,\"version\":\"1.0\"}\n", 3879), vec![
            Seen::Stage("Starting".into()),
            Seen::Result { port: 4000, version: Some("1.0".into()), build: None },
        ]);
        let mut w = LoginWatch::default();
        assert_eq!(w.feed("ST_ERROR auto-install is off\n", 3879), vec![Seen::Error("auto-install is off".into())]);
    }

    #[test]
    fn login_watch_quiet_output_means_waiting_for_the_user() {
        let mut w = LoginWatch::default();
        assert_eq!(w.tick(LOGIN_HINT_AFTER * 2), None, "no output yet (e.g. browser SSO)");
        w.feed("Enter code: ", 3879);
        assert_eq!(w.tick(Duration::from_secs(1)), None);
        assert_eq!(w.tick(LOGIN_HINT_AFTER * 2), Some(Seen::LoginPrompt));
        assert_eq!(w.tick(LOGIN_HINT_AFTER * 3), None, "only once");
    }
}
