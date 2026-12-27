use anyhow::Result;
use serde::Serialize;
use serde_json::json;
use tracing::warn;
use std::io::Read;
use tokio::time::Duration;

use crate::db::queries;
use crate::pty::output::{size_marker, SIZE_MARKER_PREFIX};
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
                kill_pty(id, &state.pty_map);
                let terminal = queries::get_terminal(&state.pool, id).await?;
                let meta_info = meta.map(req_size).transpose()?;
                spawn_and_stream(state, &terminal, project_id, meta_info).await?;
                return Ok(());
            }

            if let Some(m) = meta {
                let (cols, rows) = req_size(m)?;
                if resize_pty(id, cols, rows, &state.pty_map)? {
                    emit_size(state, id, project_id, cols, rows);
                }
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
                if let Some(screen) = state.screens.snapshot(terminal.id).await {
                    use base64::Engine;
                    result.push(TerminalSnapshot {
                        terminal,
                        logs: Vec::new(),
                        seq: screen.seq,
                        screen: Some(ScreenPayload {
                            cols: screen.cols,
                            rows: screen.rows,
                            lib_version: screen.lib_version,
                            data: base64::engine::general_purpose::STANDARD.encode(&screen.data),
                        }),
                    });
                    spawn_and_stream(state, terminal, project_id, None).await?;
                    continue;
                }

                // No emulator (Windows): the saved output, replayed by the view.
                let output = state.output.terminal(terminal.id);
                let (saved, unsaved, seq) = output
                    .snapshot(|| {
                        queries::get_recent_terminal_logs(&state.pool, terminal.id, MAX_RESTORED_LOG_BYTES as i64)
                    })
                    .await?;
                let mut logs: Vec<String> = saved.into_iter().map(|l| l.log).collect();
                logs.push(unsaved);
                let logs = crop_logs(logs, MAX_RESTORED_LOG_BYTES);
                result.push(TerminalSnapshot {
                    terminal,
                    logs: logs.into_iter().map(|log| LogEntry { log }).collect(),
                    seq,
                    screen: None,
                });

                // Spawn PTY for each terminal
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

        "get:terminal-commands" => {
            let query = data.as_str().unwrap_or("");
            let results = queries::search_commands(&state.pool, query).await?;
            let response = WsResponse::ok(msg_id, json!(results));
            state
                .broadcaster
                .send_to_client(client_id, &response.to_json());
        }

        _ => anyhow::bail!("Unknown terminal route: {name}"),
    }

    Ok(())
}

/// Terminal modes a finished program may leave enabled: leave the alternate screen,
/// mouse reporting (9, 1000-1003, 1005, 1006, 1015, 1016), focus events, bracketed
/// paste, application cursor keys/keypad; show the cursor and reset colours.
const FRESH_PROCESS_RESET: &str = "\x1b[?1049l\x1b[?9l\x1b[?1000l\x1b[?1001l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?1016l\x1b[?1004l\x1b[?2004l\x1b[?1l\x1b>\x1b[?25h\x1b[0m";

/// Record a new PTY size in the terminal's output, if it changed.
fn emit_size(state: &AppState, terminal_id: i64, project_id: i64, cols: u16, rows: u16) {
    let output = state.output.terminal(terminal_id);
    if !output.set_size(cols, rows) {
        return;
    }
    let data = size_marker(cols, rows);
    let group = project_id.to_string();
    output.emit(&state.output, &data, |seq| {
        state.screens.output(terminal_id, seq, &data);
        let msg = WsBroadcast::new("terminal-data", json!({ "data": data, "id": terminal_id, "seq": seq }));
        state.broadcaster.send_to_group(&group, &msg.to_json());
    });
}

/// Most recent log bytes restored per terminal: enough to fill a 10000-line scrollback
/// with ordinary output. Older saved output stays on disk (see `cleanup`).
pub(crate) const MAX_RESTORED_LOG_BYTES: usize = 2_000_000;

#[derive(Serialize)]
struct LogEntry {
    log: String,
}

/// A screen to restore the view from: a libghostty-vt snapshot (see `screen`).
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

/// A terminal as `get:terminals` returns it: the row plus its screen, or (without an
/// emulator) its saved output to replay.
#[derive(Serialize)]
struct TerminalSnapshot<'a> {
    #[serde(flatten)]
    terminal: &'a crate::db::models::Terminal,
    logs: Vec<LogEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    screen: Option<ScreenPayload>,
    /// Sequence number of the newest output chunk in `logs` (see `OutputLog`).
    seq: u64,
}

/// Keep the most recent `budget` bytes of `logs` (oldest first), cutting the oldest
/// kept entry at a character boundary. The size the kept output starts at goes in
/// front: the last size marker in what was cut off.
pub(crate) fn crop_logs(logs: Vec<String>, budget: usize) -> Vec<String> {
    let mut kept = Vec::new();
    let mut remaining = budget;
    let mut older = logs.into_iter().rev();
    let mut size = None;
    for log in older.by_ref() {
        if log.len() <= remaining {
            remaining -= log.len();
            kept.push(log);
            continue;
        }
        let mut start = log.len() - remaining;
        while !log.is_char_boundary(start) {
            start += 1;
        }
        if let Some((at, end)) = last_size_marker(&log, start) {
            size = Some(log[at..end].to_string());
            // Don't keep the tail of a marker the cut went through.
            start = start.max(end);
        }
        if remaining > 0 {
            kept.push(log[start..].to_string());
        }
        break;
    }
    if size.is_none() {
        size = older.find_map(|log| last_size_marker(&log, log.len()).map(|(at, end)| log[at..end].to_string()));
    }
    kept.extend(size);
    kept.reverse();
    kept
}

/// Byte range of the last complete size marker in `log` that starts before `before`.
fn last_size_marker(log: &str, before: usize) -> Option<(usize, usize)> {
    let mut search = &log[..before];
    loop {
        let at = search.rfind(SIZE_MARKER_PREFIX)?;
        if let Some(len) = log[at..].find('\x07') {
            return Some((at, at + len + 1));
        }
        search = &search[..at];
    }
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

    // Saves output in order, up to the sequence number it is told.
    let (save_tx, mut save_rx) = tokio::sync::mpsc::unbounded_channel::<u64>();
    let save_pool = state.pool.clone();
    let saver = output.clone();
    tokio::spawn(async move {
        while let Some(upto) = save_rx.recv().await {
            let saved = saver.save_upto(upto, |text| {
                let pool = save_pool.clone();
                async move { queries::save_terminal_log(&pool, tid, &text).await }
            });
            if let Err(e) = saved.await {
                warn!(terminal = tid, error = %e, "Could not save terminal output");
            }
        }
    });

    // Spawn a blocking task to read PTY output and broadcast
    tokio::task::spawn_blocking(move || {
        let emit = |data: &str| {
            output.emit(&log, data, |seq| {
                screens.output(tid, seq, data);
                let msg = WsBroadcast::new("terminal-data", json!({ "data": data, "id": tid, "seq": seq }));
                broadcaster.send_to_group(&group, &msg.to_json());
            });
        };
        let flush = |unsaved: &mut bool| {
            if std::mem::take(unsaved) {
                // Only fails once the writer task is gone (runtime shutting down).
                let _ = save_tx.send(output.last_seq());
            }
        };

        // A new shell starts here: clear modes the previous process may have left on
        // (mouse reporting, alternate screen, ...). Saved with the logs so replays reset
        // them too; otherwise mouse moves after a reload send escape codes to the shell.
        emit(FRESH_PROCESS_RESET);
        // And its logs start with its size (see `SIZE_MARKER_PREFIX`).
        output.reset_size();
        if output.set_size(cols, rows) {
            emit(&size_marker(cols, rows));
        }
        let mut unsaved = true;
        flush(&mut unsaved);

        // Read PTY in a separate thread, send chunks via channel
        let (data_tx, data_rx) = std::sync::mpsc::channel::<String>();
        std::thread::spawn(move || {
            let mut reader = reader;
            let mut buf = [0u8; 8192];
            // A character can be split across two reads; keep the partial bytes.
            let mut partial: Vec<u8> = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        partial.extend_from_slice(&buf[..n]);
                        let data = crate::utf8::take_utf8(&mut partial);
                        if data.is_empty() {
                            continue;
                        }
                        if data_tx.send(data).is_err() {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
        });

        let mut last_save = std::time::Instant::now();
        loop {
            match data_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(data) => {
                    emit(&data);
                    unsaved = true;
                    // Flush during sustained output every 500ms
                    if last_save.elapsed() >= Duration::from_millis(500) {
                        flush(&mut unsaved);
                        last_save = std::time::Instant::now();
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    // No data for 50ms — flush buffer
                    flush(&mut unsaved);
                    last_save = std::time::Instant::now();
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break, // PTY closed
            }
        }
        flush(&mut unsaved);
        // The shell is gone: so is whatever its programs published (see `bus`).
        bus.terminal_exited(tid);
        screens.process_exited(tid);
        // log_tx drops here, closing the channel so the writer task ends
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_keeps_most_recent_bytes() {
        let logs = vec!["aaaa".to_string(), "bbbb".to_string(), "cccc".to_string()];
        assert_eq!(crop_logs(logs.clone(), 100), logs);
        assert_eq!(crop_logs(logs.clone(), 6), vec!["bb", "cccc"]);
        assert_eq!(crop_logs(logs, 4), vec!["cccc"]);
        // Never cuts inside a multi-byte character.
        assert_eq!(crop_logs(vec!["xé".to_string()], 1), vec![""]);
        assert_eq!(crop_logs(vec!["éa".to_string()], 2), vec!["a"]);
    }

    #[test]
    fn crop_starts_at_the_last_dropped_size() {
        let m80 = size_marker(80, 24);
        let m120 = size_marker(120, 30);
        // Nothing dropped: unchanged.
        let logs = vec![format!("{m80}aaaa"), "bbbb".to_string()];
        assert_eq!(crop_logs(logs.clone(), 100), logs);
        // Marker in a dropped entry.
        let logs = vec![format!("{m80}aa{m120}aa"), "bbbb".to_string()];
        assert_eq!(crop_logs(logs, 4), vec![m120.clone(), "bbbb".to_string()]);
        // Marker in the dropped part of the cut entry.
        let logs = vec![format!("{m80}aaaa{m120}bbbb")];
        assert_eq!(crop_logs(logs, 2), vec![m120.clone(), "bb".to_string()]);
        // The cut goes through a marker: keep it whole, not its tail.
        let logs = vec![format!("aaaa{m120}bbbb")];
        assert_eq!(crop_logs(logs, 6), vec![m120.clone(), "bbbb".to_string()]);
        // No marker anywhere.
        assert_eq!(crop_logs(vec!["aaaa".to_string(), "bbbb".to_string()], 4), vec!["bbbb"]);
    }
}
