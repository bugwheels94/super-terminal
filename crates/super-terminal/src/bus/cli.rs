//! Command-line side of the bus: `super-terminal publish`, `install-claude-hooks`, ...

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::agent::claude;
use crate::remote::http::{host_for_url, parse_http_url};

pub struct PublishArgs {
    pub topic: String,
    pub key: Option<String>,
    /// JSON text, `-` for stdin, or plain text (sent as a JSON string).
    pub data: Option<String>,
    pub clear: bool,
    pub event: bool,
    pub ttl: Option<u64>,
    pub pid: Option<u32>,
}

/// Publish to the server this shell belongs to (`$SUPER_TERMINAL_URL`, else the local
/// default port). Returns the process exit code.
pub async fn publish(args: PublishArgs) -> i32 {
    match publish_inner(args).await {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("super-terminal publish: {e:#}");
            1
        }
    }
}

async fn publish_inner(args: PublishArgs) -> Result<()> {
    let data = match args.data.as_deref() {
        None => Value::Null,
        Some("-") => {
            let mut text = String::new();
            tokio::io::stdin().read_to_string(&mut text).await?;
            parse_data(&text)
        }
        Some(text) => parse_data(text),
    };
    let terminal = std::env::var("SUPER_TERMINAL_TERMINAL_ID").ok().and_then(|t| t.parse::<i64>().ok());
    let mut body = json!({ "topic": args.topic, "data": data, "clear": args.clear });
    if let Some(key) = &args.key {
        body["key"] = json!(key);
    }
    if args.event {
        body["retain"] = json!(false);
    }
    if let Some(ttl) = args.ttl {
        body["ttl"] = json!(ttl);
    }
    if let Some(pid) = args.pid {
        body["pid"] = json!(pid);
    }
    if let Some(t) = terminal {
        body["terminal"] = json!(t);
    }
    let (status, reply) = post("/bus/publish", &body.to_string()).await?;
    if status != 200 {
        bail!("server answered {status}: {}", reply.trim());
    }
    Ok(())
}

/// `{"a":1}` → that JSON; anything that isn't JSON → a string.
fn parse_data(text: &str) -> Value {
    let trimmed = text.trim();
    serde_json::from_str(trimmed).unwrap_or_else(|_| json!(trimmed))
}

fn server_url() -> String {
    std::env::var("SUPER_TERMINAL_URL").ok().filter(|u| !u.is_empty()).unwrap_or_else(|| "http://127.0.0.1:3879".into())
}

fn token() -> Result<String> {
    if let Ok(t) = std::env::var("SUPER_TERMINAL_BUS_TOKEN") {
        if !t.is_empty() {
            return Ok(t);
        }
    }
    let path = super::token_path();
    std::fs::read_to_string(&path)
        .map(|t| t.trim().to_string())
        .with_context(|| format!("no $SUPER_TERMINAL_BUS_TOKEN and could not read {}", path.display()))
}

/// `POST path` with a JSON body to the server; returns status and body.
async fn post(path: &str, body: &str) -> Result<(u16, String)> {
    let target = parse_http_url(&server_url())?;
    let token = token()?;
    let fut = async {
        let mut stream = TcpStream::connect((target.host.as_str(), target.port)).await?;
        let req = format!(
            "POST {}{path} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\nContent-Type: application/json\r\nX-ST-Token: {token}\r\nContent-Length: {}\r\n\r\n{body}",
            target.base_path,
            host_for_url(&target.host),
            target.port,
            body.len()
        );
        stream.write_all(req.as_bytes()).await?;
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await?;
        let text = String::from_utf8_lossy(&buf).to_string();
        let status = text
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| anyhow!("invalid HTTP response"))?;
        let body = text.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
        Ok::<_, anyhow::Error>((status, body))
    };
    tokio::time::timeout(Duration::from_secs(5), fut)
        .await
        .map_err(|_| anyhow!("timed out reaching {}", server_url()))?
        .with_context(|| format!("could not reach super-terminal at {}", server_url()))
}

fn claude_settings_path() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".claude").join("settings.json")
}

/// Add (or remove) super-terminal's hook in `~/.claude/settings.json`, keeping a backup.
pub fn install_claude_hooks(uninstall: bool) -> i32 {
    match install_inner(uninstall) {
        Ok(msg) => {
            println!("{msg}");
            0
        }
        Err(e) => {
            eprintln!("super-terminal: {e:#}");
            1
        }
    }
}

fn install_inner(uninstall: bool) -> Result<String> {
    let path = claude_settings_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "{}".into(),
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    let mut settings: Value =
        serde_json::from_str(&text).with_context(|| format!("{} is not valid JSON; not touching it", path.display()))?;
    let changed = if uninstall { claude::uninstall_hooks(&mut settings) } else { claude::install_hooks(&mut settings) };
    if !changed {
        return Ok(format!("{} already up to date", path.display()));
    }
    if path.exists() {
        let backup = path.with_extension("json.super-terminal-backup");
        std::fs::copy(&path, &backup).with_context(|| format!("backing up to {}", backup.display()))?;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(&settings)? + "\n")?;
    std::fs::rename(&tmp, &path)?;
    Ok(if uninstall {
        format!("Removed super-terminal hooks from {}", path.display())
    } else {
        format!("Installed super-terminal hooks in {} (backup: settings.json.super-terminal-backup)", path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_parsing() {
        assert_eq!(parse_data("{\"a\":1}"), json!({"a": 1}));
        assert_eq!(parse_data(" hello world \n"), json!("hello world"));
        assert_eq!(parse_data("42"), json!(42));
    }
}
