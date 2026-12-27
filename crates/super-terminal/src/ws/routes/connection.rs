//! `connection` namespace: manage remote connections, their status and login
//! terminal, and which remote projects a local project shows.

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use crate::db::models::RemoteConnection;
use crate::db::queries::{self, ConnectionInput};
use crate::remote::http::parse_http_url;
use crate::remote::spec::{ConnectionSpec, SshWord, DEFAULT_REMOTE_PORT};
use crate::ws::protocol::{WsBroadcast, WsResponse};

use super::AppState;

pub async fn handle(
    state: &AppState,
    client_id: u64,
    name: &str,
    data: &Value,
    msg_id: Option<u64>,
) -> Result<()> {
    // Always answer, so the UI sees errors instead of waiting forever.
    let response = match route(state, name, data).await {
        Ok(value) => WsResponse::ok(msg_id, value),
        Err(e) => WsResponse::err(msg_id, e.to_string()),
    };
    state.broadcaster.send_to_client(client_id, &response.to_json());
    Ok(())
}

fn id_field(data: &Value, field: &str) -> Result<i64> {
    data.get(field)
        .and_then(|v| v.as_i64())
        .ok_or_else(|| anyhow!("Missing {field}"))
}

fn broadcast(state: &AppState, name: &str, data: Value) {
    let msg = WsBroadcast::new(name, data);
    state.broadcaster.send_to_group("global", &msg.to_json());
}

async fn route(state: &AppState, name: &str, data: &Value) -> Result<Value> {
    let remotes = &state.remotes;
    match name {
        // Host aliases from ~/.ssh/config, suggested when adding an SSH connection.
        "get:ssh-hosts" => {
            let hosts = tokio::task::spawn_blocking(crate::remote::ssh_config::list_hosts).await?;
            Ok(json!(hosts))
        }

        "get:connections" => {
            let list = queries::get_connections(&state.pool).await?;
            Ok(Value::Array(list.iter().map(|c| c.to_public_json()).collect()))
        }

        "post:connection" => {
            let input = parse_input(data.get("connection").unwrap_or(&Value::Null), None)?;
            let id = queries::create_connection(&state.pool, &input).await?;
            let created = get(state, id).await?;
            broadcast(state, "response|connections-changed", json!({ "id": id }));
            Ok(created.to_public_json())
        }

        "patch:connection" => {
            let id = id_field(data, "id")?;
            let existing = get(state, id).await?;
            let input = parse_input(data.get("connection").unwrap_or(&Value::Null), Some(&existing))?;
            queries::update_connection(&state.pool, id, &input).await?;
            // Renaming alone doesn't need a new ssh session (and a new login prompt).
            let updated = get(state, id).await?;
            if needs_restart(&existing, &updated) {
                remotes.restart_if_running(id).await?;
            }
            broadcast(state, "response|connections-changed", json!({ "id": id }));
            Ok(get(state, id).await?.to_public_json())
        }

        "delete:connection" => {
            let id = id_field(data, "id")?;
            remotes.forget(id);
            let affected: Vec<i64> = sqlx::query_as::<_, (i64,)>(
                "SELECT DISTINCT project_id FROM project_remotes WHERE connection_id = ?",
            )
            .bind(id)
            .fetch_all(&state.pool)
            .await?
            .into_iter()
            .map(|r| r.0)
            .collect();
            queries::delete_connection(&state.pool, id).await?;
            broadcast(state, "response|connections-changed", json!({ "id": id }));
            for project_id in affected {
                broadcast(state, "response|project-remotes-changed", json!({ "projectId": project_id }));
            }
            Ok(Value::Null)
        }

        "connect:connection" => {
            let id = id_field(data, "id")?;
            Ok(json!(remotes.connect(id).await?))
        }

        // Run the install command from the README on the SSH host and restart its server.
        "reinstall:connection" => {
            let id = id_field(data, "id")?;
            Ok(json!(remotes.reinstall(id).await?))
        }

        "disconnect:connection" => {
            remotes.disconnect(id_field(data, "id")?);
            Ok(Value::Null)
        }

        "get:connection-statuses" => {
            let list = queries::get_connections(&state.pool).await?;
            Ok(Value::Array(list.iter().map(|c| json!(remotes.status(c.id))).collect()))
        }

        "get:connection-login" => Ok(json!(remotes.login_backlog(id_field(data, "id")?))),

        "post:connection-login-input" => {
            let id = id_field(data, "id")?;
            let input = data.get("data").and_then(|v| v.as_str()).unwrap_or("");
            remotes.login_input(id, input)?;
            Ok(Value::Null)
        }

        "patch:connection-login" => {
            let id = id_field(data, "id")?;
            let (cols, rows) = crate::ws::params::req_size(data)?;
            remotes.login_resize(id, cols, rows);
            Ok(Value::Null)
        }

        "get:project-remotes" => {
            let project_id = id_field(data, "projectId")?;
            Ok(json!(queries::get_project_remotes(&state.pool, project_id).await?))
        }

        "post:project-remote" => {
            let project_id = id_field(data, "projectId")?;
            let connection_id = id_field(data, "connectionId")?;
            get(state, connection_id).await?;
            let slug = match data.get("remoteProjectSlug").and_then(|v| v.as_str()) {
                Some(s) => s.to_string(),
                // Same name as the local project, so the remote UI shows the same project.
                None => queries::get_project(&state.pool, project_id).await?.slug,
            };
            let remote = queries::upsert_project_remote(&state.pool, project_id, connection_id, &slug).await?;
            broadcast(state, "response|project-remotes-changed", json!({ "projectId": project_id }));
            Ok(json!(remote))
        }

        // The UI reports the remote project's terminals whenever it loads them, so the
        // grid can show the right tiles next time before the remote is reachable.
        "patch:project-remote" => {
            let id = id_field(data, "id")?;
            let terminals: Vec<Value> = data
                .get("terminals")
                .and_then(|t| t.as_array())
                .ok_or_else(|| anyhow!("terminals must be a list"))?
                .iter()
                .take(200)
                .filter_map(|t| {
                    let id = t.get("id")?.as_i64()?;
                    let title = t.get("title").and_then(|v| v.as_str());
                    let minimized = t.get("minimized").and_then(|v| v.as_bool()).unwrap_or(false);
                    Some(json!({ "id": id, "title": title, "minimized": minimized }))
                })
                .collect();
            queries::set_project_remote_terminals(&state.pool, id, &Value::Array(terminals).to_string()).await?;
            Ok(Value::Null)
        }

        "delete:project-remote" => {
            let id = id_field(data, "id")?;
            if let Some(project_id) = queries::delete_project_remote(&state.pool, id).await? {
                broadcast(state, "response|project-remotes-changed", json!({ "projectId": project_id }));
            }
            Ok(Value::Null)
        }

        _ => bail!("Unknown connection route: {name}"),
    }
}

/// Whether a settings change affects how the connection is made (not just its name):
/// anything in its validated spec. Invalid settings restart too (and show the error).
fn needs_restart(old: &RemoteConnection, new: &RemoteConnection) -> bool {
    match (ConnectionSpec::try_from(old), ConnectionSpec::try_from(new)) {
        (Ok(a), Ok(b)) => a != b,
        _ => true,
    }
}

async fn get(state: &AppState, id: i64) -> Result<RemoteConnection> {
    queries::get_connection(&state.pool, id)
        .await?
        .ok_or_else(|| anyhow!("Connection {id} not found"))
}

fn opt_str(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(|x| x.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn opt_port(v: &Value, key: &str) -> Result<Option<i64>> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => match x.as_i64() {
            Some(p) if (1..=65535).contains(&p) => Ok(Some(p)),
            _ => bail!("{key} must be a port between 1 and 65535"),
        },
    }
}


fn parse_input(v: &Value, existing: Option<&RemoteConnection>) -> Result<ConnectionInput> {
    if !v.is_object() {
        bail!("Missing connection");
    }
    let kind = match existing {
        Some(e) => e.kind.clone(),
        None => opt_str(v, "type").ok_or_else(|| anyhow!("Missing connection type"))?,
    };
    let mut input = ConnectionInput {
        name: opt_str(v, "name").unwrap_or_default(),
        kind: kind.clone(),
        ssh_host: None,
        ssh_user: None,
        ssh_port: None,
        remote_port: None,
        local_port: None,
        auto_install: v.get("autoInstall").and_then(|x| x.as_bool()).unwrap_or(true),
        url: None,
        password: None,
    };
    match kind.as_str() {
        "ssh" => {
            let host = opt_str(v, "sshHost").ok_or_else(|| anyhow!("SSH host is required"))?;
            SshWord::host(&host)?;
            let user = opt_str(v, "sshUser");
            if let Some(u) = &user {
                SshWord::user(u)?;
            }
            input.ssh_port = opt_port(v, "sshPort")?;
            input.remote_port = Some(opt_port(v, "remotePort")?.unwrap_or(i64::from(DEFAULT_REMOTE_PORT)));
            input.local_port = opt_port(v, "localPort")?;
            if input.name.is_empty() {
                input.name = host.clone();
            }
            input.ssh_host = Some(host);
            input.ssh_user = user;
        }
        "http" => {
            let url = opt_str(v, "url").ok_or_else(|| anyhow!("Address is required"))?;
            parse_http_url(&url)?;
            if input.name.is_empty() {
                input.name = url.clone();
            }
            input.url = Some(url);
            // Only a token is kept (empty clears the password).
            input.password = v
                .get("password")
                .and_then(|x| x.as_str())
                .map(|p| if p.is_empty() { String::new() } else { crate::auth::stored(p) });
        }
        other => bail!("Unknown connection type: {other}"),
    }
    Ok(input)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_option_injection() {
        let bad = json!({ "type": "ssh", "sshHost": "-oProxyCommand=touch /tmp/x" });
        assert!(parse_input(&bad, None).is_err());
        let bad_user = json!({ "type": "ssh", "sshHost": "h", "sshUser": "-x" });
        assert!(parse_input(&bad_user, None).is_err());
        let spaced = json!({ "type": "ssh", "sshHost": "a b" });
        assert!(parse_input(&spaced, None).is_err());
    }

    #[test]
    fn parses_ssh_and_http() {
        let ssh = parse_input(&json!({ "type": "ssh", "sshHost": "dev-box.corp", "sshUser": "me" }), None).unwrap();
        assert_eq!(ssh.name, "dev-box.corp");
        assert_eq!(ssh.remote_port, Some(3879));
        let http = parse_input(&json!({ "type": "http", "url": "http://10.0.0.2:4000", "password": "x" }), None).unwrap();
        assert_eq!(http.password, Some(crate::auth::stored("x")));
        assert!(parse_input(&json!({ "type": "http", "url": "https://x" }), None).is_err());
        assert!(parse_input(&json!({ "type": "ssh", "sshHost": "h", "sshPort": 70000 }), None).is_err());
    }
}
