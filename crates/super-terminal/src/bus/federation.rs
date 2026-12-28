//! Mirrors the bus items of remote servers (devpods, ...) into this server's bus.
//!
//! For every running remote connection, this server keeps its own WebSocket to the
//! remote's `/ws`, over the same transport the terminals use (the SSH forward, or
//! directly for HTTP connections). On every (re)connect it takes a snapshot
//! (`bus` / `get:items`) that replaces what it held for that connection, then applies
//! the remote's `bus-change` broadcasts. While the connection is down its items stay,
//! marked `stale`. Nothing has to reach this computer from the remote side.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use serde_json::{json, Value};
use sqlx::SqlitePool;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::{header, HeaderValue};
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, info, warn};

use super::Bus;
use crate::db::queries;
use crate::remote::{ConnState, RemoteManager, Target};

/// How often running connections are looked for.
const SCAN: Duration = Duration::from_secs(2);
/// Wait before retrying a failed subscription.
const RETRY: Duration = Duration::from_secs(3);
/// A remote without the bus (an older release) is asked again this rarely.
const UNSUPPORTED_RETRY: Duration = Duration::from_secs(120);
/// How often the local-project mapping and connection name are refreshed.
const REFRESH_NAMES: Duration = Duration::from_secs(30);

pub fn start(bus: Arc<Bus>, remotes: Arc<RemoteManager>, pool: SqlitePool) {
    let active: Arc<Mutex<HashSet<i64>>> = Arc::default();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(SCAN);
        loop {
            tick.tick().await;
            for id in remotes.running_ids() {
                if !active.lock().unwrap().insert(id) {
                    continue;
                }
                let (bus, remotes, pool, active) = (bus.clone(), remotes.clone(), pool.clone(), active.clone());
                tokio::spawn(async move {
                    follow(id, &bus, &remotes, &pool).await;
                    active.lock().unwrap().remove(&id);
                });
            }
        }
    });
}

enum End {
    /// The connection went down or the socket closed: retry soon.
    Closed,
    /// The remote server doesn't know the bus (or didn't answer the snapshot request).
    Unsupported,
}

/// Follow one connection's bus while its supervisor runs.
async fn follow(id: i64, bus: &Bus, remotes: &RemoteManager, pool: &SqlitePool) {
    let mut warned_unsupported = false;
    loop {
        if !remotes.is_running(id) {
            break;
        }
        let target = remotes.target(id).filter(|_| remotes.status(id).state == ConnState::Connected);
        let Some(target) = target else {
            bus.set_remote_stale(id, true);
            tokio::time::sleep(RETRY).await;
            continue;
        };
        match session(id, &target, bus, remotes, pool).await {
            Ok(End::Closed) => debug!(connection = id, "Bus subscription closed"),
            Ok(End::Unsupported) => {
                if !warned_unsupported {
                    info!(connection = id, "Remote server has no message bus (older release); its items won't show");
                    warned_unsupported = true;
                }
                bus.set_remote_stale(id, true);
                tokio::time::sleep(UNSUPPORTED_RETRY).await;
                continue;
            }
            Err(e) => debug!(connection = id, error = %e, "Bus subscription failed"),
        }
        bus.set_remote_stale(id, true);
        tokio::time::sleep(RETRY).await;
    }
    // Stopped (user disconnect, gave up, or deleted). A deleted connection's items go.
    match queries::get_connection(pool, id).await {
        Ok(None) => bus.forget_remote(id),
        _ => bus.set_remote_stale(id, true),
    }
}

/// Names that make remote items readable here: the connection's name and, per remote
/// project, the local project showing it.
#[derive(Default)]
struct Names {
    connection: Option<String>,
    projects: HashMap<String, String>,
}

impl Names {
    async fn load(id: i64, pool: &SqlitePool) -> Self {
        let connection = queries::get_connection(pool, id).await.ok().flatten().map(|c| c.name);
        let projects = queries::local_projects_for_connection(pool, id).await.unwrap_or_default();
        Self { connection, projects }
    }

    /// Rewrite a remote item's origin for this server.
    fn localize(&self, item: &mut Value) {
        let Some(origin) = item.get_mut("origin").and_then(Value::as_object_mut) else { return };
        // `project` on the remote is the remote's slug; keep it as `remoteProject`
        // (unless this is already a localized item).
        let remote_project = origin
            .get("remoteProject")
            .cloned()
            .or_else(|| origin.get("project").cloned())
            .and_then(|v| v.as_str().map(String::from));
        origin.remove("project");
        if let Some(rp) = remote_project {
            if let Some(local) = self.projects.get(&rp) {
                origin.insert("project".into(), json!(local));
            }
            origin.insert("remoteProject".into(), json!(rp));
        }
        if let Some(name) = &self.connection {
            origin.insert("connectionName".into(), json!(name));
        }
    }
}

async fn session(id: i64, target: &Target, bus: &Bus, remotes: &RemoteManager, pool: &SqlitePool) -> anyhow::Result<End> {
    let mut request = target.ws_url().into_client_request()?;
    if let Some(cookie) = &target.cookie {
        request.headers_mut().insert(header::COOKIE, HeaderValue::from_str(cookie)?);
    }
    let (ws, _) = tokio::time::timeout(Duration::from_secs(10), tokio_tungstenite::connect_async(request)).await??;
    let (mut tx, mut rx) = ws.split();
    let req = json!({ "namespace": "bus", "name": "get:items", "id": 1 });
    tx.send(Message::Text(req.to_string().into())).await?;

    let mut names = Names::load(id, pool).await;

    // The snapshot reply; changes broadcast before it are kept and applied after it
    // when newer than the snapshot.
    let mut early: Vec<Value> = Vec::new();
    let snapshot = tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(msg) = rx.next().await {
            let Some(v) = parse(msg?) else { continue };
            if v.get("id").and_then(Value::as_u64) == Some(1) {
                return Ok::<_, anyhow::Error>(Some(v));
            }
            if v.get("name").and_then(Value::as_str) == Some("bus-change") {
                early.push(v.get("data").cloned().unwrap_or_default());
            }
        }
        Ok(None)
    })
    .await;
    // Releases before the bus (and before failed requests were answered) never reply.
    let Ok(snapshot) = snapshot else { return Ok(End::Unsupported) };
    let Some(reply) = snapshot? else { return Ok(End::Closed) };
    if let Some(error) = reply.get("error").and_then(Value::as_str) {
        if error.contains("Unknown namespace") {
            return Ok(End::Unsupported);
        }
        anyhow::bail!("snapshot failed: {error}");
    }
    let data = reply.get("data").cloned().unwrap_or_default();
    let mut last_seq = data.get("seq").and_then(Value::as_u64).unwrap_or(0);
    let items: Vec<super::Item> = data
        .get("items")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|v| {
                    let mut v = v.clone();
                    names.localize(&mut v);
                    serde_json::from_value(v).ok()
                })
                .collect()
        })
        .unwrap_or_default();
    info!(connection = id, items = items.len(), "Bus snapshot from remote");
    bus.replace_remote(id, items);

    let apply = |change: Value, last_seq: &mut u64, names: &Names| {
        let seq = change.get("seq").and_then(Value::as_u64).unwrap_or(0);
        if seq != 0 && seq <= *last_seq {
            return;
        }
        *last_seq = seq.max(*last_seq);
        let mut change = change;
        if let Some(item) = change.get_mut("item") {
            names.localize(item);
        }
        bus.apply_remote(id, &change);
    };
    for change in early {
        apply(change, &mut last_seq, &names);
    }

    let mut check = tokio::time::interval(Duration::from_secs(2));
    let mut refresh = tokio::time::interval(REFRESH_NAMES);
    refresh.tick().await;
    let mut ping = tokio::time::interval(Duration::from_secs(20));
    loop {
        tokio::select! {
            msg = rx.next() => {
                let Some(msg) = msg else { return Ok(End::Closed) };
                let msg = msg?;
                if matches!(msg, Message::Close(_)) {
                    return Ok(End::Closed);
                }
                let Some(v) = parse(msg) else { continue };
                if v.get("name").and_then(Value::as_str) == Some("bus-change") {
                    apply(v.get("data").cloned().unwrap_or_default(), &mut last_seq, &names);
                }
            }
            _ = check.tick() => {
                if !remotes.is_running(id) || remotes.status(id).state != ConnState::Connected {
                    return Ok(End::Closed);
                }
            }
            _ = refresh.tick() => {
                let fresh = Names::load(id, pool).await;
                if fresh.connection != names.connection || fresh.projects != names.projects {
                    names = fresh;
                    let n = &names;
                    bus.update_remote_origins(id, |origin| {
                        let mut v = json!({ "origin": origin });
                        n.localize(&mut v);
                        if let Ok(o) = serde_json::from_value(v["origin"].clone()) {
                            *origin = o;
                        }
                    });
                }
            }
            _ = ping.tick() => {
                if let Err(e) = tx.send(Message::Ping(Vec::new().into())).await {
                    warn!(connection = id, error = %e, "Bus subscription ping failed");
                    return Ok(End::Closed);
                }
            }
        }
    }
}

fn parse(msg: Message) -> Option<Value> {
    match msg {
        Message::Text(t) => serde_json::from_str(t.as_str()).ok(),
        Message::Binary(b) => serde_json::from_slice(&b).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localizes_remote_origins() {
        let names = Names {
            connection: Some("devpod-12".into()),
            projects: HashMap::from([("web".to_string(), "web-restaurant-manager".to_string())]),
        };
        let mut item = json!({ "origin": { "host": "devpod", "project": "web", "terminal": 4 } });
        names.localize(&mut item);
        assert_eq!(item["origin"]["project"], "web-restaurant-manager");
        assert_eq!(item["origin"]["remoteProject"], "web");
        assert_eq!(item["origin"]["connectionName"], "devpod-12");
        // Idempotent (re-localizing after a name refresh).
        names.localize(&mut item);
        assert_eq!(item["origin"]["remoteProject"], "web");
        assert_eq!(item["origin"]["project"], "web-restaurant-manager");

        let mut unmapped = json!({ "origin": { "project": "other" } });
        names.localize(&mut unmapped);
        assert!(unmapped["origin"].get("project").is_none());
        assert_eq!(unmapped["origin"]["remoteProject"], "other");
    }
}
