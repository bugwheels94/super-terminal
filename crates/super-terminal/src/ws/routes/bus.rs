//! `bus` namespace over the WebSocket, plus helpers shared with the HTTP endpoints
//! (`/bus/...` in `server`).
//!
//! - `get:items` `{topic?}`: snapshot `{items, seq, host}`; the client also starts
//!   receiving `bus-change` broadcasts (joined before the snapshot is taken, so nothing
//!   is missed).
//! - `post:publish` `Publish`: publish from this client.
//!
//! This server's side of the bus protocol (`docs/bus-protocol.md`): it publishes one
//! `project` item per project.

use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Result;
use serde_json::{json, Value};
use tokio::sync::Notify;
use tracing::debug;

use crate::bus::{self, agent, Origin, Publish, Source};
use crate::db::queries;
use crate::pty::process::running_project_ids;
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
            publish(state, serde_json::from_value(data.clone())?).await?;
            reply(json!({ "ok": true }));
        }
        _ => anyhow::bail!("Unknown bus route: {name}"),
    }
    Ok(())
}

/// Topic of this server's project items: key = slug, data `{name, running}`.
pub const PROJECT_TOPIC: &str = "project";
/// Publish a message from a client (WebSocket or HTTP).
pub async fn publish(state: &AppState, msg: Publish) -> Result<()> {
    let origin = origin_for(state, msg.terminal).await;
    state.bus.publish(msg, origin)
}

fn projects_signal() -> &'static Notify {
    static SIGNAL: OnceLock<Notify> = OnceLock::new();
    SIGNAL.get_or_init(Notify::new)
}

/// Projects may have changed (created, renamed, deleted, started, closed): republish
/// their items now instead of at the next periodic update.
pub fn projects_changed() {
    projects_signal().notify_one();
}

/// Keep one `project` item per project on the bus, so clients learn the projects and
/// whether they run without this server's own API. Updated on `projects_changed` and
/// every few seconds (shells also exit on their own); unchanged items aren't resent.
pub fn start_project_items(state: AppState) {
    tokio::spawn(async move {
        loop {
            if let Err(e) = sync_projects(&state).await {
                debug!("Could not publish project items: {e}");
            }
            tokio::select! {
                _ = projects_signal().notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(5)) => {}
            }
        }
    });
}

async fn sync_projects(state: &AppState) -> Result<()> {
    let projects = queries::get_projects(&state.pool).await?;
    let running: HashSet<i64> = running_project_ids(&state.pty_map).into_iter().collect();
    let origin = Origin { host: state.bus.host().to_string(), ..Default::default() };
    let mut current = HashSet::new();
    for p in &projects {
        // The name its window shows: "<name> | Super Terminal".
        let name = if p.slug.is_empty() { "Untitled Project" } else { p.slug.as_str() };
        let data = json!({ "name": name, "running": running.contains(&p.id) });
        state.bus.set(Source::Local, PROJECT_TOPIC, &p.slug, data, origin.clone(), None, None)?;
        current.insert(p.slug.clone());
    }
    state.bus.clear_where(|i| {
        i.topic == PROJECT_TOPIC && i.origin.connection.is_none() && i.id.starts_with("local|") && !current.contains(&i.key)
    });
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

/// An agent's report posted to `/bus/hook/<dialect>` (see `bus::agent`).
pub async fn agent_hook(state: &AppState, dialect: &str, payload: &Value, pid: Option<u32>, terminal: Option<i64>) -> Result<()> {
    let report = agent::parse(dialect, payload)?;
    let memory = agent::memory_key(&report);
    if let Some(prompt) = &report.prompt {
        state.bus.remember_prompt(&memory, Some(prompt));
    }
    let topic = agent::topic(&report.agent);
    match report.event {
        agent::Event::Needs { .. } => {
            let data = agent::needs_data(&report, state.bus.last_prompt(&memory).as_deref()).unwrap_or_default();
            let origin = origin_for(state, terminal).await;
            let pid = match pid {
                Some(p) => tokio::task::spawn_blocking(move || agent_pid(p)).await.ok().flatten(),
                None => None,
            };
            state.bus.set(Source::Local, &topic, &report.session, data, origin, pid, None)?;
        }
        agent::Event::Clear => state.bus.clear(Source::Local, &topic, &report.session),
        agent::Event::End => {
            state.bus.clear(Source::Local, &topic, &report.session);
            state.bus.remember_prompt(&memory, None);
        }
        agent::Event::Ignore => {}
    }
    Ok(())
}

/// The process to watch for a hook's `$PPID`: the agent itself. If the agent ran the
/// hook through an extra shell, `$PPID` is that short-lived shell; go up to its parent.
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
