pub mod models;
pub mod queries;

use anyhow::Result;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use std::str::FromStr;

use crate::config::database_path;

/// Initialize the SQLite database pool and run migrations.
pub async fn init() -> Result<SqlitePool> {
    let db_path = database_path();
    let db_url = format!("sqlite://{}?mode=rwc", db_path.display());

    let options = SqliteConnectOptions::from_str(&db_url)?
        .create_if_missing(true)
        .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?;

    // Owner-only: it holds terminal logs, history and connection details.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for suffix in ["", "-wal", "-shm"] {
            let path = format!("{}{suffix}", db_path.display());
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
    }

    // Create tables
    create_tables(&pool).await?;

    Ok(pool)
}

pub(crate) async fn create_tables(pool: &SqlitePool) -> Result<()> {
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS projects (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            slug TEXT NOT NULL UNIQUE,
            terminal_layout TEXT NOT NULL DEFAULT 'automatic',
            font_size INTEGER DEFAULT 14,
            number_of_logs_to_restore INTEGER DEFAULT 100,
            scrollback INTEGER DEFAULT 10000,
            terminal_theme TEXT,
            max_log_size_mb INTEGER
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS terminals (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id INTEGER,
            title TEXT,
            height INTEGER,
            width INTEGER,
            x INTEGER,
            y INTEGER,
            z INTEGER,
            minimized INTEGER,
            maximized INTEGER DEFAULT 0,
            shell TEXT,
            main_command TEXT,
            startup_commands TEXT,
            startup_environment_variables TEXT,
            cwd TEXT,
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS terminal_logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            terminal_id INTEGER NOT NULL,
            log TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (terminal_id) REFERENCES terminals(id) ON DELETE CASCADE
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS terminal_log_archives (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            terminal_id INTEGER NOT NULL,
            log TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (terminal_id) REFERENCES terminals(id) ON DELETE CASCADE
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS terminal_settings (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            terminal_id INTEGER,
            height INTEGER,
            width INTEGER,
            x INTEGER,
            y INTEGER,
            device_id TEXT NOT NULL,
            FOREIGN KEY (terminal_id) REFERENCES terminals(id) ON DELETE CASCADE
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS history_hashes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            path TEXT NOT NULL UNIQUE,
            hash TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        )",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "CREATE TABLE IF NOT EXISTS shell_scripts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            script TEXT,
            project_id INTEGER,
            parameters TEXT DEFAULT '[]',
            created_at TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
        )",
    )
    .execute(pool)
    .await?;

    // FTS5 virtual table for command history search
    sqlx::query(
        "CREATE VIRTUAL TABLE IF NOT EXISTS terminal_history USING fts5(command, historyFileId)",
    )
    .execute(pool)
    .await?;

    // Create indexes
    sqlx::query("CREATE INDEX IF NOT EXISTS idx_terminals_project_id ON terminals(project_id)")
        .execute(pool)
        .await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_terminal_logs_terminal_id ON terminal_logs(terminal_id)",
    )
    .execute(pool)
    .await?;
    sqlx::query(
        "CREATE INDEX IF NOT EXISTS idx_terminal_logs_created_at ON terminal_logs(created_at)",
    )
    .execute(pool)
    .await?;

    // Each terminal's screen as its emulator last saved it (see `screen`): a
    // libghostty-vt snapshot, restorable on the same library version.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS terminal_screens (
            terminal_id INTEGER PRIMARY KEY,
            cols INTEGER NOT NULL,
            rows INTEGER NOT NULL,
            lib_version TEXT NOT NULL,
            snapshot BLOB NOT NULL,
            updated_at TEXT NOT NULL DEFAULT (datetime('now')),
            FOREIGN KEY (terminal_id) REFERENCES terminals(id) ON DELETE CASCADE
        )",
    )
    .execute(pool)
    .await?;

    // Remote connections (SSH hosts / HTTP servers) that terminals can run on.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS connections (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            type TEXT NOT NULL CHECK (type IN ('ssh', 'http')),
            ssh_host TEXT,
            ssh_user TEXT,
            ssh_port INTEGER,
            remote_port INTEGER DEFAULT 3879,
            local_port INTEGER,
            auto_install INTEGER NOT NULL DEFAULT 1,
            url TEXT,
            password TEXT,
            created_at TEXT NOT NULL DEFAULT (datetime('now'))
        )",
    )
    .execute(pool)
    .await?;

    // A local project shows terminals of a project on a remote connection.
    sqlx::query(
        "CREATE TABLE IF NOT EXISTS project_remotes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            project_id INTEGER NOT NULL,
            connection_id INTEGER NOT NULL,
            remote_project_slug TEXT NOT NULL,
            position INTEGER NOT NULL DEFAULT 0,
            UNIQUE (project_id, connection_id),
            FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE,
            FOREIGN KEY (connection_id) REFERENCES connections(id) ON DELETE CASCADE
        )",
    )
    .execute(pool)
    .await?;

    // Migrations for existing databases
    let _ = sqlx::query("ALTER TABLE projects ADD COLUMN max_log_size_mb INTEGER")
        .execute(pool)
        .await;
    // Last known terminals of a remote project (JSON `[{id, title}]`), so the grid has
    // the right tiles before the remote is reachable.
    let _ = sqlx::query("ALTER TABLE project_remotes ADD COLUMN terminals_cache TEXT")
        .execute(pool)
        .await;
    hash_connection_passwords(pool).await?;

    // One-time data migrations, tracked by SQLite's user_version.
    let version: i64 = sqlx::query_scalar("PRAGMA user_version").fetch_one(pool).await?;
    if version < 1 {
        // The default scrollback went from 1000 to 10000 lines. Projects still on the
        // old default move to the new one.
        sqlx::query("UPDATE projects SET scrollback = 10000 WHERE scrollback IS NULL OR scrollback = 1000")
            .execute(pool)
            .await?;
        sqlx::query("PRAGMA user_version = 1").execute(pool).await?;
    }

    Ok(())
}

/// Older releases stored HTTP connection passwords in plain text; keep only the token.
async fn hash_connection_passwords(pool: &SqlitePool) -> Result<()> {
    let rows: Vec<(i64, String)> =
        sqlx::query_as("SELECT id, password FROM connections WHERE password IS NOT NULL AND password != ''")
            .fetch_all(pool)
            .await?;
    for (id, password) in rows.into_iter().filter(|(_, p)| !crate::auth::is_stored(p)) {
        sqlx::query("UPDATE connections SET password = ? WHERE id = ?")
            .bind(crate::auth::stored(&password))
            .bind(id)
            .execute(pool)
            .await?;
    }
    Ok(())
}
