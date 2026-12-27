//! `bus` namespace over the WebSocket, plus helpers shared with the HTTP endpoints
//! (`/bus/...` in `server`).
//!
//! - `get:items` `{topic?}`: snapshot `{items, seq, host}`; the client also starts
//!   receiving `bus-change` broadcasts (joined before the snapshot is taken, so nothing
//!   is missed).
//! - `post:publish` `Publish`: publish from this client.
//! - `post:reconnect-all`: retry all remote connections now (after a wake-up).

use anyhow::Result;
use serde_json::{json, Value};

use crate::bus::{self, claude, Origin, Publish, Source};
use crate::db::queries;
use crate::ws::protocol::WsResponse;

use super::AppState;

pub async fn handle(state: &AppState, client_id: u64, name: &str, data: &Value, msg_id: Option<u64>) -> Result<()> {
    let reply = |v: Value| {
        if msg_id.is_some() {
            state.broadcaster.send_to_client(client_id, &WsResponse::ok(msg_id, v).to_json());
        }
    };
    match name {
        "get:items" => {
            state.broadcaster.join_group(client_id, bus::GROUP);
            let pattern = data.get("topic").and_then(Value::as_str);
            reply(state.bus.snapshot(pattern));
        }
        "post:publish" => {
            let msg: Publish = serde_json::from_value(data.clone())?;
            let origin = origin_for(state, msg.terminal).await;
            state.bus.publish(msg, origin)?;
            reply(json!({ "ok": true }));
        }
        "post:reconnect-all" => {
            state.remotes.reconnect_all();
            reply(json!({ "ok": true }));
        }
        _ => anyhow::bail!("Unknown bus route: {name}"),
    }
    Ok(())
}

/// Origin of a message published from `terminal` (a terminal of this server) or from
/// outside any terminal.
pub async fn origin_for(state: &AppState, terminal: Option<i64>) -> Origin {
    let mut origin = Origin { host: state.bus.host().to_string(), ..Default::default() };
    let Some(tid) = terminal.filter(|t| *t > 0) else { return origin };
    let Ok(row) = queries::get_terminal(&state.pool, tid).await else { return origin };
    origin.terminal = Some(tid);
    origin.terminal_title = row.title.filter(|t| !t.is_empty());
    if let Some(pid) = row.project_id {
        if let Ok(project) = queries::get_project(&state.pool, pid).await {
            origin.project = Some(project.slug);
        }
    }
    origin
}

/// A Claude Code hook payload posted by the hook command (`/bus/hook/claude`).
pub async fn claude_hook(state: &AppState, payload: &Value, pid: Option<u32>, terminal: Option<i64>) -> Result<()> {
    let session = payload.get("session_id").and_then(Value::as_str).unwrap_or_default().to_string();
    if session.is_empty() {
        anyhow::bail!("hook payload without session_id");
    }
    if let Some(prompt) = claude::prompt(payload) {
        state.bus.remember_prompt(&session, Some(&prompt));
    }
    match claude::map(payload, state.bus.last_prompt(&session).as_deref()) {
        claude::Action::NeedsYou(data) => {
            let origin = origin_for(state, terminal).await;
            let pid = match pid {
                Some(p) => tokio::task::spawn_blocking(move || agent_pid(p)).await.ok().flatten(),
                None => None,
            };
            state.bus.set(Source::Local, claude::TOPIC, &session, data, origin, pid, None)?;
        }
        claude::Action::Clear => state.bus.clear(Source::Local, claude::TOPIC, &session),
        claude::Action::End => {
            state.bus.clear(Source::Local, claude::TOPIC, &session);
            state.bus.remember_prompt(&session, None);
        }
        claude::Action::Ignore => {}
    }
    Ok(())
}

/// The process to watch for a hook's `$PPID`: Claude itself. If Claude ran the hook
/// through an extra shell, `$PPID` is that short-lived shell; go up to its parent.
/// `None` if it isn't running (then the item has no liveness check).
fn agent_pid(pid: u32) -> Option<u32> {
    #[cfg(unix)]
    {
        let mut pid = pid;
        for _ in 0..3 {
            if pid <= 1 {
                return None;
            }
            let out = std::process::Command::new("ps").args(["-o", "ppid=,comm=", "-p", &pid.to_string()]).output().ok()?;
            let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let (ppid, comm) = line.split_once(char::is_whitespace)?;
            let name = comm.trim().rsplit('/').next().unwrap_or_default().trim_start_matches('-');
            if matches!(name, "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish") {
                pid = ppid.trim().parse().ok()?;
                continue;
            }
            return Some(pid);
        }
        None
    }
    #[cfg(not(unix))]
    {
        Some(pid)
    }
}
