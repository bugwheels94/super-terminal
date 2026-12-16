use sqlx::SqlitePool;
use std::time::Duration;
use tokio::time;
use tracing::{error, info};

use crate::db::queries;
use crate::history;

/// Saved output kept per terminal, in bytes; older output is deleted. More than a
/// restore loads (see `MAX_RESTORED_LOG_BYTES`), so a busy terminal still has its output
/// from hours ago.
pub const MAX_LOG_BYTES_PER_TERMINAL: i64 = 10_000_000;

/// Start background cleanup tasks.
pub fn start(pool: SqlitePool) {
    // Files dropped on terminals are kept for a day.
    crate::uploads::start_cleanup();

    // Old archives (logs used to be archived instead of deleted) every 4 hours
    let pool_cleanup = pool.clone();
    tokio::spawn(async move {
        run_cleanup(&pool_cleanup).await;

        let mut interval = time::interval(Duration::from_secs(4 * 60 * 60));
        interval.tick().await;
        loop {
            interval.tick().await;
            run_cleanup(&pool_cleanup).await;
        }
    });

    // Per-terminal size cap and project log size limits: now and every 10 minutes
    let pool_log_size = pool.clone();
    tokio::spawn(async move {
        let mut interval = time::interval(Duration::from_secs(10 * 60));
        loop {
            interval.tick().await;
            trim_terminal_logs(&pool_log_size).await;
            check_log_size_limits(&pool_log_size).await;
        }
    });

    // Shell history import every 30 seconds
    let pool_history = pool;
    tokio::spawn(async move {
        let mut interval = time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            if let Err(e) = history::import_history(&pool_history).await {
                error!("Shell history import failed: {}", e);
            }
        }
    });
}

async fn run_cleanup(pool: &SqlitePool) {
    info!("Running log cleanup");
    if let Err(e) = queries::delete_old_archives(pool, 7).await {
        error!("Archive cleanup failed: {}", e);
    }
}

async fn trim_terminal_logs(pool: &SqlitePool) {
    match queries::trim_terminal_logs(pool, MAX_LOG_BYTES_PER_TERMINAL).await {
        Ok(0) => {}
        Ok(removed) => info!(removed, keep_bytes = MAX_LOG_BYTES_PER_TERMINAL, "Deleted old terminal logs"),
        Err(e) => error!("Trimming terminal logs failed: {}", e),
    }
}

async fn check_log_size_limits(pool: &SqlitePool) {
    let projects = match queries::get_projects_with_log_limit(pool).await {
        Ok(p) => p,
        Err(e) => {
            error!("Failed to get projects with log limits: {}", e);
            return;
        }
    };

    for project in projects {
        if let Some(max_mb) = project.max_log_size_mb {
            let max_bytes = max_mb * 1024 * 1024;
            match queries::get_project_log_size_bytes(pool, project.id).await {
                Ok(size) if size > max_bytes => {
                    info!(
                        "Project {} logs ({} bytes) exceed limit ({} bytes), deleting",
                        project.slug, size, max_bytes
                    );
                    if let Err(e) = queries::delete_project_logs(pool, project.id).await {
                        error!("Failed to auto-delete logs for project {}: {}", project.slug, e);
                    }
                }
                Err(e) => {
                    error!("Failed to get log size for project {}: {}", project.slug, e);
                }
                _ => {}
            }
        }
    }
}
