//! Script sinks: commands run for bus changes, configured in
//! `~/.config/super-terminal/config`:
//!
//! ```yaml
//! bus:
//!   sinks:
//!     - command: ~/.config/super-terminal/sinks/hammerspoon.sh
//!       topics: ["agent/#"]   # default: everything
//!       when: new              # new (default) | changed | all
//!       timeoutMs: 5000
//! ```
//!
//! The change is passed as JSON on stdin (`{op, item}` or `{op: "event", event}`), plus
//! `BUS_OP`, `BUS_TOPIC`, `BUS_KEY`, `BUS_ID` and `BUS_STATE` (`data.state`) in the
//! environment. Runs of one sink are serialized; a sink that falls behind drops changes
//! instead of piling up processes.

use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::topic::matches_any;
use super::Change;

const QUEUE: usize = 256;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum When {
    /// Items that appear (not updates of existing ones), and events.
    #[default]
    New,
    /// Also updates whose data changed, and clears.
    Changed,
    /// Every change, including connection-down (stale) flips.
    All,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SinkConfig {
    pub command: String,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub when: When,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u64,
}

fn default_timeout() -> u64 {
    5_000
}

impl SinkConfig {
    fn wants(&self, change: &Change) -> bool {
        let topic = match change {
            Change::Set { item, .. } | Change::Clear { item } => &item.topic,
            Change::Event { event } => &event.topic,
        };
        if !self.topics.is_empty() && !matches_any(&self.topics, topic) {
            return false;
        }
        match (self.when, change) {
            (_, Change::Event { .. }) => true,
            (When::All, _) => true,
            (When::New, Change::Set { previous, .. }) => previous.is_none(),
            (When::New, Change::Clear { .. }) => false,
            (When::Changed, Change::Set { item, previous }) => {
                previous.as_ref().map_or(true, |p| p.data != item.data)
            }
            (When::Changed, Change::Clear { .. }) => true,
        }
    }
}

struct Sink {
    config: SinkConfig,
    tx: mpsc::Sender<Value>,
}

pub struct Sinks {
    sinks: Vec<Sink>,
}

impl Sinks {
    pub fn start(configs: Vec<SinkConfig>) -> Self {
        let sinks = configs
            .into_iter()
            .filter(|c| !c.command.trim().is_empty())
            .map(|config| {
                let (tx, rx) = mpsc::channel(QUEUE);
                tokio::spawn(run(config.clone(), rx));
                Sink { config, tx }
            })
            .collect();
        Self { sinks }
    }

    #[cfg(test)]
    pub fn disabled() -> Self {
        Self { sinks: Vec::new() }
    }

    pub fn dispatch(&self, change: &Change) {
        for sink in &self.sinks {
            if !sink.config.wants(change) {
                continue;
            }
            let payload = serde_json::to_value(change).unwrap_or(Value::Null);
            if sink.tx.try_send(payload).is_err() {
                warn!(command = %sink.config.command, "Bus sink is falling behind; dropped a change");
            }
        }
    }
}

async fn run(config: SinkConfig, mut rx: mpsc::Receiver<Value>) {
    while let Some(payload) = rx.recv().await {
        if let Err(e) = run_once(&config, &payload).await {
            warn!(command = %config.command, error = %e, "Bus sink failed");
        }
    }
}

async fn run_once(config: &SinkConfig, payload: &Value) -> anyhow::Result<()> {
    let op = payload.get("op").and_then(Value::as_str).unwrap_or_default();
    let body = payload.get("item").or_else(|| payload.get("event"));
    let field = |name: &str| body.and_then(|b| b.get(name)).and_then(Value::as_str).unwrap_or_default().to_string();
    let state = body
        .and_then(|b| b.get("data"))
        .and_then(|d| d.get("state"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let mut cmd = if cfg!(windows) {
        let mut c = tokio::process::Command::new("cmd");
        c.arg("/C").arg(&config.command);
        c
    } else {
        let mut c = tokio::process::Command::new("sh");
        c.arg("-c").arg(&config.command);
        c
    };
    cmd.env("BUS_OP", op)
        .env("BUS_TOPIC", field("topic"))
        .env("BUS_KEY", field("key"))
        .env("BUS_ID", field("id"))
        .env("BUS_STATE", state)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        let json = serde_json::to_vec(payload)?;
        // A script that doesn't read stdin closes it early: not an error.
        let _ = stdin.write_all(&json).await;
    }
    let out = tokio::time::timeout(Duration::from_millis(config.timeout_ms), child.wait_with_output()).await;
    match out {
        Err(_) => anyhow::bail!("timed out after {} ms", config.timeout_ms),
        Ok(Err(e)) => Err(e.into()),
        Ok(Ok(out)) if !out.status.success() => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            anyhow::bail!("exited with {}: {}", out.status, stderr.trim().chars().take(300).collect::<String>())
        }
        Ok(Ok(_)) => {
            debug!(command = %config.command, op, "Bus sink ran");
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Event, Item, Origin};
    use super::*;
    use serde_json::json;

    fn item(data: Value) -> Item {
        Item {
            id: "local|agent/claude|s".into(),
            topic: "agent/claude".into(),
            key: "s".into(),
            data,
            origin: Origin::default(),
            updated_at: 0,
            stale: false,
            pid: None,
            expires_at: None,
        }
    }

    fn sink(when: When, topics: &[&str]) -> SinkConfig {
        SinkConfig { command: "true".into(), topics: topics.iter().map(|s| s.to_string()).collect(), when, timeout_ms: 1000 }
    }

    #[test]
    fn filters() {
        let new = Change::Set { item: item(json!(1)), previous: None };
        let update = Change::Set { item: item(json!(2)), previous: Some(item(json!(1))) };
        let stale_flip = Change::Set { item: item(json!(1)), previous: Some(item(json!(1))) };
        let clear = Change::Clear { item: item(json!(1)) };
        let event = Change::Event { event: Event { topic: "ui/focus".into(), data: json!(1), origin: Origin::default(), at: 0 } };

        let s = sink(When::New, &[]);
        assert!(s.wants(&new) && !s.wants(&update) && !s.wants(&clear) && s.wants(&event));
        let s = sink(When::Changed, &[]);
        assert!(s.wants(&new) && s.wants(&update) && !s.wants(&stale_flip) && s.wants(&clear));
        let s = sink(When::All, &[]);
        assert!(s.wants(&stale_flip));
        let s = sink(When::All, &["agent/#"]);
        assert!(s.wants(&new) && !s.wants(&event));
    }

    #[tokio::test]
    async fn runs_command_with_payload() {
        let dir = std::env::temp_dir().join(format!("st-sink-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out");
        let config = SinkConfig {
            command: format!("cat > '{}'; echo \"$BUS_OP $BUS_TOPIC $BUS_STATE\" >> '{}'", out.display(), out.display()),
            topics: vec![],
            when: When::All,
            timeout_ms: 5000,
        };
        let change = Change::Set { item: item(json!({"state": "needs_input"})), previous: None };
        run_once(&config, &serde_json::to_value(&change).unwrap()).await.unwrap();
        let written = std::fs::read_to_string(&out).unwrap();
        assert!(written.contains("\"op\":\"set\""));
        assert!(written.trim_end().ends_with("set agent/claude needs_input"));
        let failing = SinkConfig { command: "exit 3".into(), ..config.clone() };
        assert!(run_once(&failing, &json!({})).await.is_err());
        let slow = SinkConfig { command: "sleep 5".into(), timeout_ms: 100, ..config };
        assert!(run_once(&slow, &json!({})).await.is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
