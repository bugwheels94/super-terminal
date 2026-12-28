//! Environment for spawning `ssh`.
//!
//! Apps started from the macOS Finder/Dock get a minimal PATH, so tools that an
//! `~/.ssh/config` relies on (SSO helpers in ProxyCommand / Match exec, Homebrew
//! binaries) would not be found. Use the user's login-shell PATH instead.

use std::sync::OnceLock;

pub fn ssh_path() -> String {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(compute_path).clone()
}

fn compute_path() -> String {
    let sep = if cfg!(windows) { ';' } else { ':' };
    let mut parts: Vec<String> = Vec::new();
    let mut push = |p: &str| {
        let p = p.trim();
        if !p.is_empty() && !parts.iter().any(|x| x == p) {
            parts.push(p.to_string());
        }
    };

    #[cfg(unix)]
    if let Some(login) = login_shell_path() {
        login.split(':').for_each(&mut push);
    }

    if let Ok(current) = std::env::var("PATH") {
        current.split(sep).for_each(&mut push);
    }

    #[cfg(unix)]
    for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"] {
        push(extra);
    }

    parts.join(&sep.to_string())
}

#[cfg(unix)]
fn login_shell_path() -> Option<String> {
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    let shell = std::env::var("SHELL").ok()?;
    let mut child = Command::new(shell)
        .args(["-l", "-c", "printf '\\n__ST_PATH__%s' \"$PATH\""])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;

    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let path = text.rsplit("__ST_PATH__").next()?.trim().to_string();
    if path.is_empty() {
        None
    } else {
        Some(path)
    }
}
