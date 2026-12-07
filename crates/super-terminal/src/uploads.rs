//! Files dropped on a terminal: stored on the terminal's own server (so a remote
//! terminal gets a path on the remote machine) under `~/.config/super-terminal/uploads`,
//! and deleted a day later.
//!
//! They arrive over the WebSocket in chunks (a WebSocket frame is limited to 16 MB),
//! appended to `.partial-<id>` and renamed to `<id>-<name>` with the last one.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{bail, Context, Result};
use tokio::io::AsyncWriteExt;
use tracing::{info, warn};

/// Largest file accepted.
pub const MAX_BYTES: u64 = 100 * 1024 * 1024;
/// Uploads (and abandoned partial ones) older than this are deleted.
pub const KEEP_FOR: Duration = Duration::from_secs(24 * 60 * 60);

pub fn dir() -> PathBuf {
    crate::config::config_dir().join("uploads")
}

/// A safe file name: the last path component, only `[A-Za-z0-9._-]`, not hidden.
fn file_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' })
        .collect();
    let cleaned = cleaned.trim_start_matches('.');
    // Keep the extension when shortening.
    let cleaned = if cleaned.len() > 100 {
        let ext = cleaned.rsplit_once('.').map(|(_, e)| e).filter(|e| e.len() <= 10).unwrap_or("");
        format!("{}.{ext}", &cleaned[..90])
    } else {
        cleaned.to_string()
    };
    if cleaned.is_empty() { "file".into() } else { cleaned }
}

fn valid_id(id: &str) -> bool {
    (6..=32).contains(&id.len()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// One chunk of an upload, as checked for `append`.
pub struct Chunk<'a> {
    /// Chosen by the client, random; names the partial file between chunks.
    pub id: &'a str,
    pub name: &'a str,
    /// Where this chunk goes: the number of bytes received so far.
    pub offset: u64,
    pub bytes: &'a [u8],
    pub last: bool,
}

/// Store a chunk in `dir`. Returns the file's path once the last chunk is in.
pub async fn append(dir: &Path, chunk: Chunk<'_>) -> Result<Option<PathBuf>> {
    if !valid_id(chunk.id) {
        bail!("Invalid upload id");
    }
    let name = file_name(chunk.name);
    if chunk.offset + chunk.bytes.len() as u64 > MAX_BYTES {
        bail!("Files up to {} MB can be dropped", MAX_BYTES / 1024 / 1024);
    }
    create_private_dir(dir)?;
    let partial = dir.join(format!(".partial-{}", chunk.id));

    let mut options = tokio::fs::OpenOptions::new();
    if chunk.offset == 0 {
        options.write(true).create_new(true);
    } else {
        options.append(true);
    }
    #[cfg(unix)]
    options.mode(0o600);
    let mut file = options.open(&partial).await.context("Could not store the file")?;
    // Chunks are sent one after another; anything else is a broken or repeated upload.
    if file.metadata().await?.len() != chunk.offset {
        bail!("Upload chunk out of order");
    }
    file.write_all(chunk.bytes).await?;
    file.flush().await?;
    drop(file);

    if !chunk.last {
        return Ok(None);
    }
    let path = dir.join(format!("{}-{name}", chunk.id));
    tokio::fs::rename(&partial, &path).await?;
    Ok(Some(path))
}

fn create_private_dir(dir: &Path) -> Result<()> {
    if dir.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(dir).context("Could not create the uploads folder")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Delete files in `dir` last changed more than `age` ago. Returns how many.
pub fn remove_older_than(dir: &Path, age: Duration) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        let old = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|elapsed| elapsed > age);
        if meta.is_file() && old {
            match std::fs::remove_file(entry.path()) {
                Ok(()) => removed += 1,
                Err(e) => warn!(path = %entry.path().display(), error = %e, "Could not delete old upload"),
            }
        }
    }
    removed
}

/// Delete expired uploads now and every hour.
pub fn start_cleanup() {
    tokio::spawn(async {
        let mut interval = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            interval.tick().await;
            let removed = tokio::task::spawn_blocking(|| remove_older_than(&dir(), KEEP_FOR))
                .await
                .unwrap_or(0);
            if removed > 0 {
                info!(removed, "Deleted uploads older than a day");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(file_name("Screenshot 2026-12-06 at 10.00.png"), "Screenshot_2026-12-06_at_10.00.png");
        assert_eq!(file_name("../../etc/passwd.png"), "passwd.png");
        assert_eq!(file_name("C:\\x\\..\\.hidden.jpg"), "hidden.jpg");
        assert_eq!(file_name(""), "file");
        let long = format!("{}.png", "a".repeat(200));
        assert_eq!(file_name(&long), format!("{}.png", "a".repeat(90)));
        assert!(valid_id("abc123") && !valid_id("../x") && !valid_id("ABCDEF") && !valid_id("a"));
    }

    #[tokio::test]
    async fn chunks_and_cleanup() {
        let dir = std::env::temp_dir().join(format!("st-uploads-{}", std::process::id()));
        let chunk = |offset, bytes: &'static [u8], last| Chunk { id: "abc123", name: "a b.png", offset, bytes, last };
        assert_eq!(append(&dir, chunk(0, b"hello ", false)).await.unwrap(), None);
        // Repeated or skipped chunks are refused.
        assert!(append(&dir, chunk(0, b"hello ", false)).await.is_err());
        assert!(append(&dir, chunk(3, b"x", false)).await.is_err());
        let path = append(&dir, chunk(6, b"world", true)).await.unwrap().unwrap();
        assert_eq!(path, dir.join("abc123-a_b.png"));
        assert_eq!(std::fs::read(&path).unwrap(), b"hello world");

        let script = Chunk { id: "abc124", name: "run.sh", offset: 0, bytes: b"x", last: true };
        let script = append(&dir, script).await.unwrap().unwrap();
        assert_eq!(script, dir.join("abc124-run.sh"));

        assert_eq!(remove_older_than(&dir, KEEP_FOR), 0);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(remove_older_than(&dir, Duration::ZERO), 2);
        assert!(!path.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
