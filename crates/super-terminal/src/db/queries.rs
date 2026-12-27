use anyhow::Result;
use sqlx::SqlitePool;

use super::models::*;

// ─── Projects ───────────────────────────────────────────────────────────────

pub async fn get_projects(pool: &SqlitePool) -> Result<Vec<Project>> {
    let rows = sqlx::query_as::<_, Project>("SELECT * FROM projects")
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

pub async fn get_project(pool: &SqlitePool, id: i64) -> Result<Project> {
    let row = sqlx::query_as::<_, Project>("SELECT * FROM projects WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await?;
    Ok(row)
}

pub async fn get_project_by_slug(pool: &SqlitePool, slug: &str) -> Result<Option<Project>> {
    let row = sqlx::query_as::<_, Project>("SELECT * FROM projects WHERE slug = ?")
        .bind(slug)
        .fetch_optional(pool)
        .await?;
    Ok(row)
}

pub async fn create_project(pool: &SqlitePool, slug: &str, theme_json: &str) -> Result<i64> {
    let result = sqlx::query(
        "INSERT INTO projects (slug, font_size, terminal_theme, scrollback) VALUES (?, 14, ?, 10000)",
    )
    .bind(slug)
    .bind(theme_json)
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn update_project(pool: &SqlitePool, id: i64, updates: &serde_json::Value) -> Result<()> {
    update_row(pool, "projects", PROJECT_COLUMNS, id, updates).await
}

pub async fn delete_project(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM projects WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

// ─── Terminals ──────────────────────────────────────────────────────────────

pub async fn get_terminals_by_project(pool: &SqlitePool, project_id: i64) -> Result<Vec<Terminal>> {
    let rows = sqlx::query_as::<_, Terminal>("SELECT * FROM terminals WHERE project_id = ?")
        .bind(project_id)
        .fetch_all(pool)
        .await?;
    Ok(rows)
}

pub async fn get_terminal(pool: &SqlitePool, id: i64) -> Result<Terminal> {
    let row = sqlx::query_as::<_, Terminal>("SELECT * FROM terminals WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await?;
    Ok(row)
}

pub async fn create_terminal(
    pool: &SqlitePool,
    project_id: i64,
    title: &str,
    height: i64,
    width: i64,
    x: i64,
    y: i64,
) -> Result<i64> {
    let result = sqlx::query(
        "INSERT INTO terminals (project_id, title, height, width, x, y) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(project_id)
    .bind(title)
    .bind(height)
    .bind(width)
    .bind(x)
    .bind(y)
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn create_terminal_from_data(
    pool: &SqlitePool,
    project_id: i64,
    data: &serde_json::Value,
) -> Result<Terminal> {
    let title = data
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("New Terminal");
    let height = data.get("height").and_then(|v| v.as_i64()).unwrap_or(250);
    let width = data.get("width").and_then(|v| v.as_i64()).unwrap_or(400);
    let x = data.get("x").and_then(|v| v.as_i64()).unwrap_or(0);
    let y = data.get("y").and_then(|v| v.as_i64()).unwrap_or(0);
    let shell = data.get("shell").and_then(|v| v.as_str());
    let cwd = data.get("cwd").and_then(|v| v.as_str());
    let main_command = data.get("mainCommand").and_then(|v| v.as_str());
    let startup_commands = data.get("startupCommands").and_then(|v| v.as_str());
    let startup_env = data
        .get("startupEnvironmentVariables")
        .and_then(|v| v.as_str());

    let result = sqlx::query(
        "INSERT INTO terminals (project_id, title, height, width, x, y, shell, cwd, main_command, startup_commands, startup_environment_variables) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(project_id)
    .bind(title)
    .bind(height)
    .bind(width)
    .bind(x)
    .bind(y)
    .bind(shell)
    .bind(cwd)
    .bind(main_command)
    .bind(startup_commands)
    .bind(startup_env)
    .execute(pool)
    .await?;

    get_terminal(pool, result.last_insert_rowid()).await
}

pub async fn update_terminal(
    pool: &SqlitePool,
    id: i64,
    updates: &serde_json::Value,
) -> Result<()> {
    update_row(pool, "terminals", TERMINAL_COLUMNS, id, updates).await
}

pub async fn delete_terminal(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM terminals WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    delete_terminal_screen(pool, id).await
}

// ─── Terminal Screens ───────────────────────────────────────────────────────

/// A terminal's saved screen: (cols, rows, libghostty-vt version, snapshot).
pub async fn get_terminal_screen(pool: &SqlitePool, terminal_id: i64) -> Result<Option<(u16, u16, String, Vec<u8>)>> {
    let row: Option<(i64, i64, String, Vec<u8>)> =
        sqlx::query_as("SELECT cols, rows, lib_version, snapshot FROM terminal_screens WHERE terminal_id = ?")
            .bind(terminal_id)
            .fetch_optional(pool)
            .await?;
    Ok(row.map(|(cols, rows, version, snapshot)| (cols.clamp(1, u16::MAX as i64) as u16, rows.clamp(1, u16::MAX as i64) as u16, version, snapshot)))
}

pub async fn save_terminal_screen(
    pool: &SqlitePool,
    terminal_id: i64,
    (cols, rows): (u16, u16),
    lib_version: &str,
    snapshot: &[u8],
) -> Result<()> {
    sqlx::query(
        "INSERT INTO terminal_screens (terminal_id, cols, rows, lib_version, snapshot, updated_at)
         VALUES (?, ?, ?, ?, ?, datetime('now'))
         ON CONFLICT(terminal_id) DO UPDATE SET cols = excluded.cols, rows = excluded.rows,
             lib_version = excluded.lib_version, snapshot = excluded.snapshot, updated_at = excluded.updated_at",
    )
    .bind(terminal_id)
    .bind(cols as i64)
    .bind(rows as i64)
    .bind(lib_version)
    .bind(snapshot)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_terminal_screen(pool: &SqlitePool, terminal_id: i64) -> Result<()> {
    sqlx::query("DELETE FROM terminal_screens WHERE terminal_id = ?")
        .bind(terminal_id)
        .execute(pool)
        .await?;
    Ok(())
}

// ─── Terminal Logs ──────────────────────────────────────────────────────────

pub async fn save_terminal_log(pool: &SqlitePool, terminal_id: i64, log: &str) -> Result<()> {
    sqlx::query("INSERT INTO terminal_logs (terminal_id, log) VALUES (?, ?)")
        .bind(terminal_id)
        .bind(log)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn get_terminal_logs(
    pool: &SqlitePool,
    terminal_id: i64,
    limit: i64,
) -> Result<Vec<TerminalLog>> {
    // Get most recent logs, then reverse to chronological order
    let rows = sqlx::query_as::<_, TerminalLog>(
        "SELECT * FROM terminal_logs WHERE terminal_id = ? ORDER BY id DESC LIMIT ?",
    )
    .bind(terminal_id)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().rev().collect())
}

/// The newest logs of a terminal (oldest first) up to about `max_bytes`: whole entries,
/// plus the one that crosses the limit (callers crop it). By size, not count: a busy
/// program (Claude Code, a dev server redrawing) writes many entries a minute, so a fixed
/// number of them can be just the last minute of redraws.
pub async fn get_recent_terminal_logs(
    pool: &SqlitePool,
    terminal_id: i64,
    max_bytes: i64,
) -> Result<Vec<TerminalLog>> {
    let rows = sqlx::query_as::<_, TerminalLog>(
        "SELECT id, terminal_id, log, created_at FROM (
             SELECT *, SUM(length(CAST(log AS BLOB))) OVER (ORDER BY id DESC) AS newer_bytes,
                    length(CAST(log AS BLOB)) AS bytes
             FROM terminal_logs WHERE terminal_id = ?1
         )
         WHERE newer_bytes - bytes < ?2
         ORDER BY id DESC",
    )
    .bind(terminal_id)
    .bind(max_bytes)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().rev().collect())
}

// ─── Log Cleanup ────────────────────────────────────────────────────────────

/// Delete each terminal's saved output beyond its newest `max_bytes` (the entry crossing
/// the limit is kept, as in `get_recent_terminal_logs`). Returns how many entries were
/// deleted.
pub async fn trim_terminal_logs(pool: &SqlitePool, max_bytes: i64) -> Result<u64> {
    let over: Vec<(i64,)> = sqlx::query_as(
        "SELECT terminal_id FROM terminal_logs GROUP BY terminal_id
         HAVING SUM(length(CAST(log AS BLOB))) > ?",
    )
    .bind(max_bytes)
    .fetch_all(pool)
    .await?;
    let mut removed = 0;
    for (terminal_id,) in over {
        // Everything up to the newest entry that has `max_bytes` or more newer than it
        // (ids grow with time).
        removed += sqlx::query(
            "DELETE FROM terminal_logs WHERE terminal_id = ?1 AND id <= (
                 SELECT MAX(id) FROM (
                     SELECT id, SUM(length(CAST(log AS BLOB))) OVER (ORDER BY id DESC)
                                - length(CAST(log AS BLOB)) AS newer_bytes
                     FROM terminal_logs WHERE terminal_id = ?1
                 )
                 WHERE newer_bytes >= ?2
             )",
        )
        .bind(terminal_id)
        .bind(max_bytes)
        .execute(pool)
        .await?
        .rows_affected();
    }
    Ok(removed)
}

pub async fn delete_old_archives(pool: &SqlitePool, days: i64) -> Result<()> {
    sqlx::query(
        "DELETE FROM terminal_log_archives WHERE created_at < datetime('now', ? || ' days')",
    )
    .bind(-days)
    .execute(pool)
    .await?;

    sqlx::query("VACUUM").execute(pool).await.ok();
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(pool).await.ok();
    Ok(())
}

pub async fn delete_project_screens(pool: &SqlitePool, project_id: i64) -> Result<()> {
    sqlx::query("DELETE FROM terminal_screens WHERE terminal_id IN (SELECT id FROM terminals WHERE project_id = ?)")
        .bind(project_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn delete_project_logs(pool: &SqlitePool, project_id: i64) -> Result<()> {
    sqlx::query(
        "DELETE FROM terminal_logs WHERE terminal_id IN (SELECT id FROM terminals WHERE project_id = ?)",
    )
    .bind(project_id)
    .execute(pool)
    .await?;

    sqlx::query(
        "DELETE FROM terminal_log_archives WHERE terminal_id IN (SELECT id FROM terminals WHERE project_id = ?)",
    )
    .bind(project_id)
    .execute(pool)
    .await?;

    sqlx::query("VACUUM").execute(pool).await.ok();
    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(pool).await.ok();
    Ok(())
}

pub async fn get_project_log_size_bytes(pool: &SqlitePool, project_id: i64) -> Result<i64> {
    let row: (i64,) = sqlx::query_as(
        "SELECT COALESCE(SUM(LENGTH(log)), 0) FROM (
            SELECT log FROM terminal_logs WHERE terminal_id IN (SELECT id FROM terminals WHERE project_id = ?)
            UNION ALL
            SELECT log FROM terminal_log_archives WHERE terminal_id IN (SELECT id FROM terminals WHERE project_id = ?)
        )",
    )
    .bind(project_id)
    .bind(project_id)
    .fetch_one(pool)
    .await?;
    Ok(row.0)
}

pub async fn get_projects_with_log_limit(pool: &SqlitePool) -> Result<Vec<Project>> {
    let rows = sqlx::query_as::<_, Project>(
        "SELECT * FROM projects WHERE max_log_size_mb IS NOT NULL",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

// ─── Shell Scripts ──────────────────────────────────────────────────────────

pub async fn get_scripts(pool: &SqlitePool, project_id: i64) -> Result<Vec<ShellScript>> {
    let rows = sqlx::query_as::<_, ShellScript>(
        "SELECT * FROM shell_scripts WHERE project_id = ? OR project_id IS NULL",
    )
    .bind(project_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn get_script(pool: &SqlitePool, id: i64) -> Result<ShellScript> {
    let row = sqlx::query_as::<_, ShellScript>("SELECT * FROM shell_scripts WHERE id = ?")
        .bind(id)
        .fetch_one(pool)
        .await?;
    Ok(row)
}

pub async fn create_script(
    pool: &SqlitePool,
    project_id: Option<i64>,
    name: &str,
    script: Option<&str>,
    parameters: &str,
) -> Result<ShellScript> {
    let result = sqlx::query(
        "INSERT INTO shell_scripts (project_id, name, script, parameters) VALUES (?, ?, ?, ?)",
    )
    .bind(project_id)
    .bind(name)
    .bind(script)
    .bind(parameters)
    .execute(pool)
    .await?;
    get_script(pool, result.last_insert_rowid()).await
}

pub async fn update_script(
    pool: &SqlitePool,
    id: i64,
    updates: &serde_json::Value,
) -> Result<()> {
    update_row(pool, "shell_scripts", SCRIPT_COLUMNS, id, updates).await
}

pub async fn delete_script(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM shell_scripts WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

// ─── History ────────────────────────────────────────────────────────────────

pub async fn get_history_hash(pool: &SqlitePool, path: &str) -> Result<Option<HistoryHash>> {
    let row =
        sqlx::query_as::<_, HistoryHash>("SELECT * FROM history_hashes WHERE path = ?")
            .bind(path)
            .fetch_optional(pool)
            .await?;
    Ok(row)
}

pub async fn upsert_history_hash(pool: &SqlitePool, path: &str, hash: &str) -> Result<i64> {
    let result = sqlx::query(
        "INSERT INTO history_hashes (path, hash) VALUES (?, ?)
         ON CONFLICT(path) DO UPDATE SET hash = excluded.hash",
    )
    .bind(path)
    .bind(hash)
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn search_commands(pool: &SqlitePool, query: &str) -> Result<Vec<CommandResult>> {
    let chunks: Vec<String> = query
        .trim()
        .split(|c: char| c.is_whitespace() || c == '-' || c == '.')
        .filter(|s| !s.is_empty())
        .map(|s| format!("\"{}\"*", s))
        .collect();

    if chunks.is_empty() {
        return Ok(vec![]);
    }

    let fts_query = chunks.join(" OR ");
    let rows = sqlx::query_as::<_, CommandResult>(
        "SELECT DISTINCT command FROM terminal_history WHERE terminal_history MATCH ? ORDER BY rank LIMIT 10",
    )
    .bind(&fts_query)
    .fetch_all(pool)
    .await
    .unwrap_or_default();

    Ok(rows)
}

pub async fn update_history_commands(
    pool: &SqlitePool,
    commands: &[String],
    history_file_id: i64,
) -> Result<()> {
    // Delete existing entries for this history file
    sqlx::query("DELETE FROM terminal_history WHERE historyFileId = ?")
        .bind(history_file_id)
        .execute(pool)
        .await?;

    // Insert in chunks of 500
    for chunk in commands.chunks(500) {
        let placeholders: Vec<String> = chunk.iter().map(|_| format!("(?, {})", history_file_id)).collect();
        let sql = format!(
            "INSERT INTO terminal_history(command, historyFileId) VALUES{}",
            placeholders.join(",")
        );
        let mut query = sqlx::query(&sql);
        for cmd in chunk {
            query = query.bind(cmd);
        }
        query.execute(pool).await?;
    }

    Ok(())
}

// ─── Partial updates ────────────────────────────────────────────────────────

/// Columns clients may change, per table. Request keys are camelCase versions of these;
/// anything else (ids, unknown or newer fields) is ignored.
const PROJECT_COLUMNS: &[&str] = &[
    "slug",
    "terminal_layout",
    "font_size",
    "number_of_logs_to_restore",
    "scrollback",
    "terminal_theme",
    "max_log_size_mb",
];
const TERMINAL_COLUMNS: &[&str] = &[
    "title",
    "height",
    "width",
    "x",
    "y",
    "z",
    "minimized",
    "maximized",
    "shell",
    "main_command",
    "startup_commands",
    "startup_environment_variables",
    "cwd",
];
const SCRIPT_COLUMNS: &[&str] = &["name", "script", "project_id", "parameters"];

/// A value bound to an UPDATE, typed like the JSON it came from.
#[derive(Debug, Clone, PartialEq)]
enum Bind {
    Null,
    Int(i64),
    Real(f64),
    Text(String),
}

impl Bind {
    /// `null` clears the column; booleans are 0/1; objects and arrays are stored as JSON text.
    fn from_json(value: &serde_json::Value) -> Self {
        use serde_json::Value;
        match value {
            Value::Null => Bind::Null,
            Value::Bool(b) => Bind::Int(i64::from(*b)),
            Value::Number(n) => n.as_i64().map(Bind::Int).unwrap_or_else(|| Bind::Real(n.as_f64().unwrap_or(0.0))),
            Value::String(s) => Bind::Text(s.clone()),
            other => Bind::Text(other.to_string()),
        }
    }
}

/// `SET` assignments for `updates`: only keys naming an allowed column (absent keys
/// stay untouched). Column names come from `allowed`, never from the request.
fn assignments(allowed: &[&'static str], updates: &serde_json::Value) -> Result<Vec<(&'static str, Bind)>> {
    let obj = updates.as_object().ok_or_else(|| anyhow::anyhow!("expected object"))?;
    let mut out = Vec::new();
    for (key, value) in obj {
        let column = to_snake_case(key);
        match allowed.iter().find(|c| **c == column) {
            Some(column) => out.push((*column, Bind::from_json(value))),
            None => tracing::debug!(key = %key, "Ignoring field that can't be updated"),
        }
    }
    Ok(out)
}

async fn update_row(
    pool: &SqlitePool,
    table: &'static str,
    allowed: &[&'static str],
    id: i64,
    updates: &serde_json::Value,
) -> Result<()> {
    let assignments = assignments(allowed, updates)?;
    if assignments.is_empty() {
        return Ok(());
    }
    let mut query = sqlx::QueryBuilder::<sqlx::Sqlite>::new(format!("UPDATE {table} SET "));
    let mut set = query.separated(", ");
    for (column, value) in assignments {
        set.push(format!("{column} = "));
        match value {
            Bind::Null => set.push_bind_unseparated(None::<String>),
            Bind::Int(n) => set.push_bind_unseparated(n),
            Bind::Real(f) => set.push_bind_unseparated(f),
            Bind::Text(t) => set.push_bind_unseparated(t),
        };
    }
    query.push(" WHERE id = ").push_bind(id);
    query.build().execute(pool).await?;
    Ok(())
}

// ─── Helpers ────────────────────────────────────────────────────────────────

/// Convert camelCase to snake_case for DB column mapping.
fn to_snake_case(s: &str) -> String {
    let mut result = String::new();
    for (i, c) in s.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                result.push('_');
            }
            result.push(c.to_lowercase().next().unwrap());
        } else {
            result.push(c);
        }
    }
    result
}

// ─── Remote connections ─────────────────────────────────────────────────────

/// Validated connection fields for create/update.
#[derive(Debug, Clone)]
pub struct ConnectionInput {
    pub name: String,
    pub kind: String,
    pub ssh_host: Option<String>,
    pub ssh_user: Option<String>,
    pub ssh_port: Option<i64>,
    pub remote_port: Option<i64>,
    pub local_port: Option<i64>,
    pub auto_install: bool,
    pub url: Option<String>,
    /// `None` keeps the stored password (updates only).
    pub password: Option<String>,
}

pub async fn get_connections(pool: &SqlitePool) -> Result<Vec<RemoteConnection>> {
    let rows = sqlx::query_as::<_, RemoteConnection>(
        "SELECT id, name, type, ssh_host, ssh_user, ssh_port, remote_port, local_port, auto_install, url, password
         FROM connections ORDER BY name COLLATE NOCASE, id",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

pub async fn get_connection(pool: &SqlitePool, id: i64) -> Result<Option<RemoteConnection>> {
    let row = sqlx::query_as::<_, RemoteConnection>(
        "SELECT id, name, type, ssh_host, ssh_user, ssh_port, remote_port, local_port, auto_install, url, password
         FROM connections WHERE id = ?",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    Ok(row)
}

pub async fn create_connection(pool: &SqlitePool, c: &ConnectionInput) -> Result<i64> {
    let result = sqlx::query(
        "INSERT INTO connections (name, type, ssh_host, ssh_user, ssh_port, remote_port, local_port, auto_install, url, password)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&c.name)
    .bind(&c.kind)
    .bind(&c.ssh_host)
    .bind(&c.ssh_user)
    .bind(c.ssh_port)
    .bind(c.remote_port)
    .bind(c.local_port)
    .bind(c.auto_install as i64)
    .bind(&c.url)
    .bind(&c.password)
    .execute(pool)
    .await?;
    Ok(result.last_insert_rowid())
}

pub async fn update_connection(pool: &SqlitePool, id: i64, c: &ConnectionInput) -> Result<()> {
    sqlx::query(
        "UPDATE connections SET name = ?, ssh_host = ?, ssh_user = ?, ssh_port = ?, remote_port = ?,
         local_port = ?, auto_install = ?, url = ?, password = COALESCE(?, password) WHERE id = ?",
    )
    .bind(&c.name)
    .bind(&c.ssh_host)
    .bind(&c.ssh_user)
    .bind(c.ssh_port)
    .bind(c.remote_port)
    .bind(c.local_port)
    .bind(c.auto_install as i64)
    .bind(&c.url)
    .bind(&c.password)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn delete_connection(pool: &SqlitePool, id: i64) -> Result<()> {
    sqlx::query("DELETE FROM project_remotes WHERE connection_id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    sqlx::query("DELETE FROM connections WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// For a connection: remote project slug → slug of the local project showing it.
pub async fn local_projects_for_connection(
    pool: &SqlitePool,
    connection_id: i64,
) -> Result<std::collections::HashMap<String, String>> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT pr.remote_project_slug, p.slug FROM project_remotes pr
         JOIN projects p ON p.id = pr.project_id
         WHERE pr.connection_id = ? ORDER BY pr.position, pr.id",
    )
    .bind(connection_id)
    .fetch_all(pool)
    .await?;
    let mut map = std::collections::HashMap::new();
    for (remote, local) in rows {
        map.entry(remote).or_insert(local);
    }
    Ok(map)
}

pub async fn get_project_remotes(pool: &SqlitePool, project_id: i64) -> Result<Vec<ProjectRemote>> {
    let rows = sqlx::query_as::<_, ProjectRemote>(
        "SELECT id, project_id, connection_id, remote_project_slug, position, terminals_cache
         FROM project_remotes WHERE project_id = ? ORDER BY position, id",
    )
    .bind(project_id)
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

/// Link a connection to a project (idempotent) and return the link.
pub async fn upsert_project_remote(
    pool: &SqlitePool,
    project_id: i64,
    connection_id: i64,
    remote_project_slug: &str,
) -> Result<ProjectRemote> {
    sqlx::query(
        "INSERT INTO project_remotes (project_id, connection_id, remote_project_slug, position)
         VALUES (?, ?, ?, (SELECT COALESCE(MAX(position), -1) + 1 FROM project_remotes WHERE project_id = ?))
         ON CONFLICT (project_id, connection_id) DO NOTHING",
    )
    .bind(project_id)
    .bind(connection_id)
    .bind(remote_project_slug)
    .bind(project_id)
    .execute(pool)
    .await?;
    let row = sqlx::query_as::<_, ProjectRemote>(
        "SELECT id, project_id, connection_id, remote_project_slug, position, terminals_cache
         FROM project_remotes WHERE project_id = ? AND connection_id = ?",
    )
    .bind(project_id)
    .bind(connection_id)
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Remember the remote project's terminals (JSON text) for a link.
pub async fn set_project_remote_terminals(pool: &SqlitePool, id: i64, terminals_json: &str) -> Result<()> {
    sqlx::query("UPDATE project_remotes SET terminals_cache = ? WHERE id = ?")
        .bind(terminals_json)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Remove a link; returns the project id it belonged to.
pub async fn delete_project_remote(pool: &SqlitePool, id: i64) -> Result<Option<i64>> {
    let project_id: Option<(i64,)> =
        sqlx::query_as("SELECT project_id FROM project_remotes WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await?;
    sqlx::query("DELETE FROM project_remotes WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(project_id.map(|r| r.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn assignments_only_use_allowed_columns() {
        let updates = json!({
            "title": "x",
            "mainCommand": null,
            "maximized": true,
            "height": 12.5,
            "id": 99,
            "title = 'pwned', cwd": "y",
            "somethingNewer": 1
        });
        let mut got = assignments(TERMINAL_COLUMNS, &updates).unwrap();
        got.sort_by_key(|(c, _)| *c);
        assert_eq!(
            got,
            vec![
                ("height", Bind::Real(12.5)),
                ("main_command", Bind::Null),
                ("maximized", Bind::Int(1)),
                ("title", Bind::Text("x".into())),
            ]
        );
        assert!(assignments(TERMINAL_COLUMNS, &json!("nope")).is_err());
    }

    #[tokio::test]
    async fn update_row_round_trip() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        super::super::create_tables(&pool).await.unwrap();
        let project = create_project(&pool, "p", "{}").await.unwrap();
        let terminal = create_terminal_from_data(&pool, project, &json!({ "title": "a", "mainCommand": "ls" })).await.unwrap();
        update_terminal(&pool, terminal.id, &json!({ "title": "b", "mainCommand": null, "bogus": 1, "id": 5 }))
            .await
            .unwrap();
        let t = get_terminal(&pool, terminal.id).await.unwrap();
        assert_eq!(t.id, terminal.id);
        assert_eq!(t.title.as_deref(), Some("b"));
        assert_eq!(t.main_command, None);
        update_project(&pool, project, &json!({ "terminalTheme": { "background": "#000" }, "fontSize": 16 }))
            .await
            .unwrap();
        let p = get_project(&pool, project).await.unwrap();
        assert_eq!(p.font_size, Some(16));
        assert_eq!(p.terminal_theme.as_deref(), Some(r##"{"background":"#000"}"##));
    }

    #[tokio::test]
    async fn trims_each_terminal_to_its_newest_logs() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        super::super::create_tables(&pool).await.unwrap();
        let project = create_project(&pool, "p", "{}").await.unwrap();
        let a = create_terminal_from_data(&pool, project, &json!({})).await.unwrap().id;
        let b = create_terminal_from_data(&pool, project, &json!({})).await.unwrap().id;
        // 2 bytes each, except "é5" (3 bytes: bytes, not characters).
        for log in ["a0", "a1", "a2", "a3", "a4", "é5", "a6"] {
            save_terminal_log(&pool, a, log).await.unwrap();
        }
        for i in 0..3 {
            save_terminal_log(&pool, b, &format!("b{i}")).await.unwrap();
        }
        // a keeps a6, é5 and a4 (7 bytes), plus a3, the entry crossing the 8-byte limit.
        assert_eq!(trim_terminal_logs(&pool, 8).await.unwrap(), 3);
        let logs = |t| {
            let pool = pool.clone();
            async move { get_terminal_logs(&pool, t, 100).await.unwrap().into_iter().map(|l| l.log).collect::<Vec<_>>() }
        };
        assert_eq!(logs(a).await, ["a3", "a4", "é5", "a6"]);
        assert_eq!(logs(b).await, ["b0", "b1", "b2"]);
        // Kept entries are not trimmed again.
        assert_eq!(trim_terminal_logs(&pool, 8).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn recent_logs_by_size() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        super::super::create_tables(&pool).await.unwrap();
        let project = create_project(&pool, "p", "{}").await.unwrap();
        let t = create_terminal_from_data(&pool, project, &json!({})).await.unwrap().id;
        let other = create_terminal_from_data(&pool, project, &json!({})).await.unwrap().id;
        for log in ["0123456789", "abcde", "é€", "xyz"] {
            save_terminal_log(&pool, t, log).await.unwrap();
        }
        save_terminal_log(&pool, other, "other").await.unwrap();
        let recent = |max| {
            let pool = pool.clone();
            async move {
                get_recent_terminal_logs(&pool, t, max).await.unwrap().into_iter().map(|l| l.log).collect::<Vec<_>>()
            }
        };
        // Bytes, not characters: "é€" is 5 bytes. The entry crossing the limit is included.
        assert_eq!(recent(3).await, ["xyz"]);
        assert_eq!(recent(4).await, ["é€", "xyz"]);
        assert_eq!(recent(8).await, ["é€", "xyz"]);
        assert_eq!(recent(9).await, ["abcde", "é€", "xyz"]);
        assert_eq!(recent(1_000).await, ["0123456789", "abcde", "é€", "xyz"]);
    }
}
