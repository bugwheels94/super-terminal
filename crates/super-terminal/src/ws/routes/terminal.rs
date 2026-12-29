use anyhow::Result;
use serde::Serialize;
use serde_json::json;
use tracing::warn;
use std::io::Read;
use tokio::time::Duration;

use crate::db::queries;
use crate::pty::process::{kill_pty, resize_pty, spawn_pty, take_pty_reader, write_to_pty};
use crate::ws::protocol::{WsBroadcast, WsResponse};

use super::AppState;
use crate::ws::params::{req_i64, req_id, req_size};

pub async fn handle(
    state: &AppState,
    client_id: u64,
    name: &str,
    data: &serde_json::Value,
    msg_id: Option<u64>,
) -> Result<()> {
    match name {
        "post:terminal" => {
            let project_id = req_i64(data, "projectId")?;
            let terminal_data = data.get("terminal").cloned().unwrap_or(json!({}));

            let terminal =
                queries::create_terminal_from_data(&state.pool, project_id, &terminal_data).await?;

            spawn_and_stream(state, &terminal, project_id, None).await?;

            let broadcast = WsBroadcast::new(
                "response|post:terminal",
                json!({ "terminal": terminal, "projectId": project_id }),
            );
            state
                .broadcaster
                .send_to_group(&project_id.to_string(), &broadcast.to_json());
        }

        "clone:terminal" => {
            let project_id = req_i64(data, "projectId")?;
            let terminal_id = req_i64(data, "id")?;

            // The clone opens in the folder this terminal is in now.
            crate::pty::cwd::save(&state.pool, &state.pty_map, Some(terminal_id)).await;
            let old_terminal = queries::get_terminal(&state.pool, terminal_id).await?;
            let clone_data = json!({
                "title": format!("{}-clone", old_terminal.title.as_deref().unwrap_or("Terminal")),
                "height": old_terminal.height,
                "width": old_terminal.width,
                "x": old_terminal.x.unwrap_or(0),
                "y": old_terminal.y.unwrap_or(0),
                "shell": old_terminal.shell,
                "cwd": old_terminal.cwd,
                "mainCommand": old_terminal.main_command,
                "startupCommands": old_terminal.startup_commands,
                "startupEnvironmentVariables": old_terminal.startup_environment_variables,
            });

            let terminal =
                queries::create_terminal_from_data(&state.pool, project_id, &clone_data).await?;

            spawn_and_stream(state, &terminal, project_id, None).await?;

            let broadcast = WsBroadcast::new(
                "response|post:terminal",
                json!({ "terminal": terminal, "projectId": project_id }),
            );
            state
                .broadcaster
                .send_to_group(&project_id.to_string(), &broadcast.to_json());
        }

        "patch:terminal" => {
            let id = req_i64(data, "id")?;
            let project_id = req_i64(data, "projectId")?;
            let terminal_data = data.get("terminal").cloned().unwrap_or(json!({}));

            let restart = terminal_data
                .get("restart")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let meta = terminal_data.get("meta");

            if restart {
                crate::pty::cwd::save(&state.pool, &state.pty_map, Some(id)).await;
                kill_pty(id, &state.pty_map);
                let terminal = queries::get_terminal(&state.pool, id).await?;
                let meta_info = meta.map(req_size).transpose()?;
                spawn_and_stream(state, &terminal, project_id, meta_info).await?;
                return Ok(());
            }

            if let Some(m) = meta {
                let (cols, rows) = req_size(m)?;
                // Between two chunks of output, so the screen resizes where the PTY did.
                state.output.terminal(id).in_order(|| -> Result<()> {
                    if resize_pty(id, cols, rows, &state.pty_map)? {
                        state.screens.resize(id, cols, rows);
                    }
                    Ok(())
                })?;
                return Ok(());
            }

            // Validate YAML env vars if present
            if let Some(env_str) = terminal_data
                .get("startupEnvironmentVariables")
                .and_then(|v| v.as_str())
            {
                if !env_str.is_empty() {
                    if serde_yaml::from_str::<serde_json::Value>(env_str).is_err() {
                        return Err(anyhow::anyhow!(
                            "Invalid YAML for startup Environment Variables"
                        ));
                    }
                }
            }

            // Filter out meta/restart/id before updating DB
            let mut update_obj = terminal_data.clone();
            if let Some(obj) = update_obj.as_object_mut() {
                obj.remove("meta");
                obj.remove("restart");
                obj.remove("id");
            }

            if update_obj
                .as_object()
                .map(|o| !o.is_empty())
                .unwrap_or(false)
            {
                queries::update_terminal(&state.pool, id, &update_obj).await?;
            }

            let updated = queries::get_terminal(&state.pool, id).await?;
            let broadcast = WsBroadcast::new(
                "response|patch:terminal",
                json!({
                    "terminal": updated,
                    "projectId": project_id,
                    "terminalId": id,
                }),
            );
            state
                .broadcaster
                .send_to_group(&project_id.to_string(), &broadcast.to_json());
        }

        "delete:terminal" => {
            let id = req_i64(data, "id")?;
            let project_id = req_i64(data, "projectId")?;

            kill_pty(id, &state.pty_map);
            state.screens.remove(id);
            queries::delete_terminal(&state.pool, id).await?;
            state.output.forget(id);

            let broadcast = WsBroadcast::new(
                "response|delete:terminal",
                json!({ "terminalId": id, "projectId": project_id }),
            );
            state
                .broadcaster
                .send_to_group(&project_id.to_string(), &broadcast.to_json());
        }

        "get:terminals" => {
            let project_id = req_id(data)?;

            // Checks the project exists.
            queries::get_project(&state.pool, project_id).await?;
            let terminals = queries::get_terminals_by_project(&state.pool, project_id).await?;

            // Join the project's group before taking snapshots: output after a snapshot
            // must reach this client (see `OutputLog`).
            state.broadcaster.join_group(client_id, &project_id.to_string());
            let mut result = Vec::new();
            for terminal in &terminals {
                // The screen its emulator keeps (see `screen`): exact, whatever the output.
                state.screens.ensure(terminal.id, project_id).await;
                let output = state.output.terminal(terminal.id);
                let snapshot = match state.screens.snapshot(terminal.id, &output).await {
                    Some(screen) => {
                        use base64::Engine;
                        TerminalSnapshot {
                            terminal,
                            seq: screen.seq,
                            screen: Some(ScreenPayload {
                                cols: screen.cols,
                                rows: screen.rows,
                                lib_version: screen.lib_version,
                                data: base64::engine::general_purpose::STANDARD.encode(&screen.data),
                            }),
                        }
                    }
                    // No emulator (Windows servers): the view starts empty, with the
                    // output from now on.
                    None => {
                        let seq = output.last_seq();
                        TerminalSnapshot { terminal, seq, screen: None }
                    }
                };
                result.push(snapshot);
                spawn_and_stream(state, terminal, project_id, None).await?;
            }

            let response = WsResponse::ok(msg_id, json!(result));
            state
                .broadcaster
                .send_to_client(client_id, &response.to_json());

            let broadcast = WsBroadcast::new("response|post:running-projects", json!(project_id));
            state
                .broadcaster
                .send_to_group("global", &broadcast.to_json());
        }

        "post:terminal-command" => {
            let terminal_id = req_i64(data, "terminalId")?;
            let command = data
                .get("command")
                .and_then(|v| v.as_str())
                .unwrap_or("");

            write_to_pty(terminal_id, command, &state.pty_map)?;
        }

        // A chunk of a file dropped on a terminal (see `uploads`); the reply to the
        // last one has the stored file's path.
        "post:terminal-upload" => {
            use base64::Engine;
            let text = |field: &str| {
                data.get(field)
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| anyhow::anyhow!("Missing {field}"))
            };
            let offset = u64::try_from(req_i64(data, "offset")?)?;
            let bytes = base64::engine::general_purpose::STANDARD.decode(text("data")?)?;
            let chunk = crate::uploads::Chunk {
                id: text("id")?,
                name: text("name")?,
                offset,
                bytes: &bytes,
                last: data.get("last").and_then(|v| v.as_bool()).unwrap_or(false),
            };
            let path = crate::uploads::append(&crate::uploads::dir(), chunk).await?;
            let response = WsResponse::ok(msg_id, json!({ "path": path }));
            state.broadcaster.send_to_client(client_id, &response.to_json());
        }

        // Commands the shell integration marked on a terminal's screen (see `screen`),
        // for jumping between them and copying their output. Null without an emulator.
        "get:terminal-marks" => {
            let terminal_id = req_i64(data, "terminalId")?;
            let commands = state.screens.commands(terminal_id).await;
            let response = WsResponse::ok(msg_id, json!(commands));
            state.broadcaster.send_to_client(client_id, &response.to_json());
        }

        _ => anyhow::bail!("Unknown terminal route: {name}"),
    }

    Ok(())
}

/// Terminal modes a finished program may leave enabled: leave the alternate screen,
/// mouse reporting (9, 1000-1003, 1005, 1006, 1015, 1016), focus events, bracketed
/// paste, synchronized output, application cursor keys/keypad, the kitty keyboard
/// protocol (pop all its flags) and xterm's modifyOtherKeys; show the cursor and reset
/// colours. Claude Code killed when the app quits leaves kitty keyboard flags on, and
/// the shell would then get Option+Left as `ESC [1;3D` (typed as D).
///
/// Leaving the alternate screen (1049) also restores the saved cursor, even when the
/// alternate screen isn't in use. A program killed on the normal screen (Claude Code
/// when the app quits) may have saved it long before, and the new shell's prompt
/// would then erase everything below that point. So save the cursor first (`ESC 7`):
/// each screen keeps its own, so on the normal screen the cursor stays where it is,
/// and on the alternate screen it still returns to where that program started.
pub(crate) const FRESH_PROCESS_RESET: &str = "\x1b7\x1b[?1049l\x1b[?9l\x1b[?1000l\x1b[?1001l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?1016l\x1b[?1004l\x1b[?2004l\x1b[?2026l\x1b[?1l\x1b>\x1b[<99u\x1b[>4m\x1b[?25h\x1b[0m";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ScreenPayload {
    cols: u16,
    rows: u16,
    /// The view restores it only with the same libghostty-vt version.
    lib_version: &'static str,
    /// Base64.
    data: String,
}

/// A terminal as `get:terminals` returns it: the row plus its screen (none without an
/// emulator).
#[derive(Serialize)]
struct TerminalSnapshot<'a> {
    #[serde(flatten)]
    terminal: &'a crate::db::models::Terminal,
    #[serde(skip_serializing_if = "Option::is_none")]
    screen: Option<ScreenPayload>,
    /// Sequence number of the newest output chunk in `screen` (see `OutputLog`).
    seq: u64,
}

/// Spawn a PTY and start streaming its output to WebSocket clients (and its screen
/// emulator, see `screen`).
async fn spawn_and_stream(
    state: &AppState,
    terminal: &crate::db::models::Terminal,
    project_id: i64,
    meta: Option<(u16, u16)>,
) -> Result<()> {
    // Before any output: the screen starts from what was saved.
    state.screens.ensure(terminal.id, project_id).await;
    // A new shell starts at the size its view last had, until the view sends its own.
    let size = match meta {
        Some(size) => Some(size),
        None => state.screens.size(terminal.id).await,
    };
    let (cols, rows) = size.unwrap_or((80, 30));

    spawn_pty(
        terminal.id,
        project_id,
        terminal.shell.as_deref(),
        terminal.cwd.as_deref(),
        terminal.startup_environment_variables.as_deref(),
        cols,
        rows,
        &state.pty_map,
    )?;

    // Take the reader for this PTY's output
    let reader = match take_pty_reader(terminal.id, &state.pty_map) {
        Ok(r) => r,
        Err(_) => return Ok(()), // Already taken or failed
    };

    let broadcaster = state.broadcaster.clone();
    let tid = terminal.id;
    let group = project_id.to_string();
    let startup_commands = terminal.startup_commands.clone();
    let pty_map = state.pty_map.clone();
    let log = state.output.clone();
    let output = log.terminal(tid);
    let bus = state.bus.clone();
    let screens = state.screens.clone();

    // Read the PTY's output and send it to the view and the screen, until it closes.
    tokio::task::spawn_blocking(move || {
        let emit = |data: &str| {
            output.emit(&log, |seq| {
                screens.output(tid, seq, data);
                let msg = WsBroadcast::new("terminal-data", json!({ "data": data, "id": tid, "seq": seq }));
                broadcaster.send_to_group(&group, &msg.to_json());
            });
        };

        // A new shell starts here: clear modes the previous process may have left on
        // (mouse reporting, alternate screen, ...); otherwise mouse moves after a reload
        // send escape codes to the shell. The view and the screen emulator both see it.
        emit(FRESH_PROCESS_RESET);
        // And the screen takes the new PTY's size.
        output.in_order(|| screens.resize(tid, cols, rows));

        let mut reader = reader;
        let mut buf = [0u8; 8192];
        // A character can be split across two reads; keep the partial bytes.
        let mut partial: Vec<u8> = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    partial.extend_from_slice(&buf[..n]);
                    let data = crate::utf8::take_utf8(&mut partial);
                    if !data.is_empty() {
                        emit(&data);
                    }
                }
            }
        }
        // The shell is gone: so is whatever its programs published (see `bus`).
        bus.terminal_exited(tid);
        screens.process_exited(tid);
    });

    // Send startup commands after a short delay
    if let Some(ref cmds) = startup_commands {
        if !cmds.is_empty() {
            let pty_map = pty_map.clone();
            let cmds = format!("{}\n", cmds);
            let tid = terminal.id;
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if let Err(e) = write_to_pty(tid, &cmds, &pty_map) {
                    warn!(terminal = tid, error = %e, "Could not send startup commands");
                }
            });
        }
    }

    Ok(())
}
