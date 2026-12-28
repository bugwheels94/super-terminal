//! Background-server helpers for the headless binary: a state file describing the
//! running server, `ensure` (start in the background unless already running) and
//! `stop`. Used over SSH by the desktop app's remote connections.

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::config_dir;
use crate::remote::http;

#[derive(Debug, Serialize, Deserialize)]
pub struct State {
    pub pid: u32,
    pub port: u16,
    pub version: String,
}

pub fn state_path() -> PathBuf {
    config_dir().join("headless.json")
}

fn log_path() -> PathBuf {
    config_dir().join("headless.log")
}

pub fn write_state(port: u16) {
    let state = State { pid: std::process::id(), port, version: env!("CARGO_PKG_VERSION").into() };
    let path = state_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string(&state) {
        if let Err(e) = fs::write(&path, text) {
            // Without it, `stop` and `ensure` can't find this server.
            tracing::warn!(path = %path.display(), error = %e, "Could not write the server state file");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
    }
}

/// Remove the state file if it still describes this process.
pub fn remove_state() {
    if read_state().map(|s| s.pid == std::process::id()).unwrap_or(false) {
        let _ = fs::remove_file(state_path());
    }
}

pub fn read_state() -> Option<State> {
    serde_json::from_str(&fs::read_to_string(state_path()).ok()?).ok()
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        // Signal 0 only checks that the process exists.
        unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

async fn probe(port: u16) -> Option<http::Health> {
    http::health("127.0.0.1", port, None, Duration::from_secs(2)).await.ok()
}

fn print_result(status: &str, port: u16, health: Option<&http::Health>) {
    let version = health
        .and_then(|h| h.version.clone())
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    let build = health
        .and_then(|h| h.build.clone())
        .unwrap_or_else(|| crate::BUILD_HASH.to_string());
    println!(
        "ST_RESULT {}",
        json!({ "status": status, "port": port, "version": version, "build": build })
    );
}

fn describe_build(health: &http::Health) -> String {
    health.build.clone().unwrap_or_else(|| "an older release".into())
}

/// Make sure a server is running and print `ST_RESULT {...}` (or `ST_ERROR ...`).
/// With `replace_other_builds`, a running server that is not this binary's build is
/// stopped and replaced (its terminals' shells restart; logs are kept).
/// Returns the process exit code.
pub async fn ensure(port: u16, replace_other_builds: bool) -> i32 {
    let other_build =
        |h: &http::Health| replace_other_builds && h.build.as_deref() != Some(crate::BUILD_HASH);

    if let Some(state) = read_state() {
        if pid_alive(state.pid) {
            if let Some(health) = probe(state.port).await {
                if !other_build(&health) {
                    print_result("running", state.port, Some(&health));
                    return 0;
                }
                println!(
                    "Replacing running super-terminal ({}) with build {}",
                    describe_build(&health),
                    crate::BUILD_HASH
                );
                terminate(state.pid);
                if !wait_until_down(state.port).await {
                    println!("ST_ERROR Could not stop the running super-terminal (pid {})", state.pid);
                    return 1;
                }
            }
        }
    }
    // A server started some other way (e.g. a Homebrew service, or an older release).
    if let Some(health) = probe(port).await {
        if !other_build(&health) {
            print_result("running", port, Some(&health));
            return 0;
        }
        println!(
            "Replacing running super-terminal ({}) with build {}",
            describe_build(&health),
            crate::BUILD_HASH
        );
        match health.pid {
            Some(pid) if pid != std::process::id() => terminate(pid),
            // Older releases don't report their pid.
            _ => terminate_other_headless_processes(),
        }
        if !wait_until_down(port).await {
            println!("ST_ERROR Could not stop the super-terminal running on port {port}");
            return 1;
        }
    }

    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            println!("ST_ERROR Cannot find own executable: {e}");
            return 1;
        }
    };
    let _ = fs::create_dir_all(config_dir());
    let log = match fs::OpenOptions::new().create(true).append(true).open(log_path()) {
        Ok(f) => f,
        Err(e) => {
            println!("ST_ERROR Cannot open {}: {e}", log_path().display());
            return 1;
        }
    };

    let mut cmd = std::process::Command::new(exe);
    cmd.arg("--port")
        .arg(port.to_string())
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone().map(Into::into).unwrap_or(std::process::Stdio::null()))
        .stderr(log);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // New session, ignore SIGHUP: keep running after the SSH session ends.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                libc::signal(libc::SIGHUP, libc::SIG_IGN);
                Ok(())
            });
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            println!("ST_ERROR Cannot start super-terminal: {e}");
            return 1;
        }
    };

    for _ in 0..60 {
        tokio::time::sleep(Duration::from_millis(250)).await;
        if let Some(health) = probe(port).await {
            print_result("started", port, Some(&health));
            return 0;
        }
        if let Ok(Some(status)) = child.try_wait() {
            println!(
                "ST_ERROR super-terminal exited ({status}). {}",
                log_tail(5).replace('\n', " | ")
            );
            return 1;
        }
    }
    println!(
        "ST_ERROR super-terminal did not start on port {port}. {}",
        log_tail(5).replace('\n', " | ")
    );
    1
}

fn terminate(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
    #[cfg(not(unix))]
    {
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .status();
    }
}

/// Stop this user's other super-terminal-headless processes (older releases that
/// don't report a pid).
fn terminate_other_headless_processes() {
    #[cfg(unix)]
    {
        let uid = unsafe { libc::getuid() }.to_string();
        let Ok(out) = std::process::Command::new("pgrep")
            .args(["-u", &uid, "-f", "super-terminal-headless"])
            .output()
        else {
            return;
        };
        let own = std::process::id();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|l| l.trim().parse::<u32>().ok())
            .filter(|pid| *pid != own)
            .for_each(terminate);
    }
}

/// Wait (up to ~10s) until nothing answers on the port any more.
async fn wait_until_down(port: u16) -> bool {
    for _ in 0..40 {
        if probe(port).await.is_none() {
            // Give the old process a moment to release the socket.
            tokio::time::sleep(Duration::from_millis(300)).await;
            return true;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    false
}

/// Stop the background server described by the state file.
pub async fn stop() -> i32 {
    let Some(state) = read_state() else {
        eprintln!("No running super-terminal found");
        return 1;
    };
    // The state file can be stale (crash, kill -9) and its pid reused by an unrelated
    // process: only signal it if the server on that port reports the same pid.
    let verified = probe(state.port).await.and_then(|h| h.pid) == Some(state.pid);
    if !verified {
        let _ = fs::remove_file(state_path());
        eprintln!("No running super-terminal found (removed stale state for pid {})", state.pid);
        return 1;
    }
    #[cfg(unix)]
    let ok = unsafe { libc::kill(state.pid as libc::pid_t, libc::SIGTERM) == 0 };
    #[cfg(not(unix))]
    let ok = std::process::Command::new("taskkill")
        .args(["/PID", &state.pid.to_string(), "/F"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        let _ = fs::remove_file(state_path());
        println!("Stopped super-terminal (pid {})", state.pid);
        0
    } else {
        eprintln!("Could not stop pid {}", state.pid);
        1
    }
}

fn log_tail(lines: usize) -> String {
    let text = fs::read_to_string(log_path()).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}
