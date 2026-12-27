use sqlx::SqlitePool;
use std::time::Duration;
use tokio::time;
use tracing::error;

use crate::history;

/// Start background tasks: cleanup of dropped files and shell history import.
pub fn start(pool: SqlitePool) {
    // Files dropped on terminals are kept for a day.
    crate::uploads::start_cleanup();

    // Shell history import every 30 seconds
    tokio::spawn(async move {
        let mut interval = time::interval(Duration::from_secs(30));
        loop {
            interval.tick().await;
            if let Err(e) = history::import_history(&pool).await {
                error!("Shell history import failed: {}", e);
            }
        }
    });
}
