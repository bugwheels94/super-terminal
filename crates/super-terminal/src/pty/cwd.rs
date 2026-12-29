//! The folder each terminal's shell is in, read from the OS and kept in the terminal's
//! `cwd`, so a new shell starts where the last one was. Read every few seconds, and
//! right before a shell is replaced, cloned or the server stops.
//!
//! Not while the terminal has startup commands: those run in every new shell and expect
//! the folder they were set up in. Not on Windows yet: `cwd` stays as it is there.

use std::time::Duration;

use sqlx::SqlitePool;
use tracing::warn;

use super::PtyMap;
use crate::db::queries;

const INTERVAL: Duration = Duration::from_secs(5);

/// Keep saving the folders of all running shells.
pub async fn track(pool: SqlitePool, pty_map: PtyMap) {
    loop {
        tokio::time::sleep(INTERVAL).await;
        save(&pool, &pty_map, None).await;
    }
}

/// Save the folder of one terminal's shell, or of all.
pub async fn save(pool: &SqlitePool, pty_map: &PtyMap, terminal_id: Option<i64>) {
    let shells: Vec<(i64, u32)> = {
        let map = pty_map.lock().unwrap();
        map.iter()
            .filter(|(id, _)| terminal_id.is_none_or(|t| t == **id))
            .filter_map(|(id, p)| Some((*id, p.child.process_id()?)))
            .collect()
    };
    let folders: Vec<(i64, String)> =
        shells.into_iter().filter_map(|(id, pid)| Some((id, of_process(pid)?))).collect();
    if folders.is_empty() {
        return;
    }
    if let Err(e) = queries::save_terminal_folders(pool, &folders).await {
        warn!(error = %e, "Could not save the terminals' folders");
    }
}

/// The folder a process is in. None if it has exited or the folder is gone.
fn of_process(pid: u32) -> Option<String> {
    let path = read(pid)?;
    std::path::Path::new(&path).is_dir().then_some(path)
}

#[cfg(target_os = "linux")]
fn read(pid: u32) -> Option<String> {
    std::fs::read_link(format!("/proc/{pid}/cwd")).ok()?.into_os_string().into_string().ok()
}

#[cfg(target_os = "macos")]
fn read(pid: u32) -> Option<String> {
    let size = std::mem::size_of::<libc::proc_vnodepathinfo>() as libc::c_int;
    // SAFETY: plain data, for which all zeroes is valid.
    let mut info: libc::proc_vnodepathinfo = unsafe { std::mem::zeroed() };
    // SAFETY: `info` is `size` bytes long.
    let written = unsafe {
        libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDVNODEPATHINFO, 0, (&raw mut info).cast(), size)
    };
    if written != size {
        return None;
    }
    let field = &info.pvi_cdir.vip_path;
    // SAFETY: the whole field, a C string in a fixed buffer.
    let bytes = unsafe { std::slice::from_raw_parts(field.as_ptr().cast::<u8>(), std::mem::size_of_val(field)) };
    let path = std::ffi::CStr::from_bytes_until_nul(bytes).ok()?;
    path.to_str().ok().map(str::to_string)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn read(_pid: u32) -> Option<String> {
    None
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests {
    use super::*;
    use crate::pty::{new_pty_map, process};
    use serde_json::json;

    #[tokio::test]
    async fn follows_the_shell_unless_it_has_startup_commands() {
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        crate::db::create_tables(&pool).await.unwrap();
        let project = queries::create_project(&pool, "p", "{}").await.unwrap();
        let tmp = std::env::temp_dir().canonicalize().unwrap();
        let dir = tmp.join(format!("st cwd $é {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (start, moved) = (tmp.to_str().unwrap(), dir.to_str().unwrap());

        let plain = queries::create_terminal_from_data(&pool, project, &json!({ "cwd": start })).await.unwrap().id;
        let startup = json!({ "cwd": start, "startupCommands": "ls" });
        let startup = queries::create_terminal_from_data(&pool, project, &startup).await.unwrap().id;
        let map = new_pty_map();
        for id in [plain, startup] {
            process::spawn_pty(id, project, Some("/bin/sh"), Some(start), None, 80, 30, &map).unwrap();
            process::write_to_pty(id, &format!("cd '{moved}'\n"), &map).unwrap();
        }

        let folder = |id| {
            let pool = pool.clone();
            async move { queries::get_terminal(&pool, id).await.unwrap().cwd.unwrap() }
        };
        for _ in 0..100 {
            save(&pool, &map, None).await;
            if folder(plain).await == moved {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(folder(plain).await, moved);
        assert_eq!(folder(startup).await, start);

        // A new shell starts there, whatever characters are in the name.
        process::kill_pty(plain, &map);
        process::spawn_pty(plain, project, Some("/bin/sh"), Some(moved), None, 80, 30, &map).unwrap();
        let pid = map.lock().unwrap()[&plain].child.process_id().unwrap();
        assert_eq!(of_process(pid).as_deref(), Some(moved));

        // A folder that is gone isn't saved.
        std::fs::remove_dir(&dir).unwrap();
        assert_eq!(of_process(pid), None);
        process::kill_project_ptys(project, &map);
    }
}
