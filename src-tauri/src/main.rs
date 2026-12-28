#[cfg(target_os = "macos")]
mod dock;

use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

static WINDOW_COUNT: AtomicUsize = AtomicUsize::new(0);

/// Open another app window on the embedded server's UI.
fn open_window<R: tauri::Runtime, M: tauri::Manager<R>>(manager: &M, url: &str) -> tauri::Result<()> {
    let n = WINDOW_COUNT.fetch_add(1, Ordering::Relaxed);
    let label = if n == 0 { "main".to_string() } else { format!("main-{n}") };
    tauri::WebviewWindowBuilder::new(
        manager,
        label,
        tauri::WebviewUrl::External(url.parse().expect("valid server url")),
    )
    .title("Super Terminal")
    // The page titles itself after the open project; show that in the title bar, the
    // Window menu, the dock's window list and the taskbar.
    .on_document_title_changed(|window, title| {
        let title = if title.trim().is_empty() { "Super Terminal" } else { title.as_str() };
        if let Err(e) = window.set_title(title) {
            tracing::warn!("Could not set the window title: {e}");
        }
    })
    .inner_size(1200.0, 800.0)
    .min_inner_size(800.0, 600.0)
    // Let the page handle dropped files (files dropped on a terminal are uploaded);
    // Tauri's own handler would take them before the page sees them.
    .disable_drag_drop_handler()
    .build()?;
    Ok(())
}

/// Address the window uses to reach the embedded server.
fn local_url(config: &super_terminal::Config) -> String {
    let host = match config.host.as_str() {
        "" | "0.0.0.0" | "::" | "[::]" => "127.0.0.1".to_string(),
        h if h.contains(':') && !h.starts_with('[') => format!("[{h}]"),
        h => h.to_string(),
    };
    format!("http://{host}:{}", config.port)
}

/// Wait (briefly) until the server accepts connections so the window doesn't load an error page.
fn wait_for_server(url: &str, timeout: Duration) {
    let addr = url.trim_start_matches("http://").replace(['[', ']'], "");
    let addr = match addr.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().unwrap_or(0)),
        None => return,
    };
    let start = Instant::now();
    while start.elapsed() < timeout {
        if TcpStream::connect((addr.0.as_str(), addr.1)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    tracing::warn!("Server at {url} not reachable after {timeout:?}; opening window anyway");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "super_terminal=info".into()),
        )
        .init();

    let rt = tokio::runtime::Runtime::new().expect("Failed to create tokio runtime");

    tauri::Builder::default()
        .setup(move |app| {
            // Start the local backend server; it also serves the UI.
            let config = super_terminal::Config::load().unwrap_or_default();
            let url = local_url(&config);
            std::thread::spawn(move || {
                rt.block_on(async {
                    if let Err(e) = super_terminal::start_server(config).await {
                        eprintln!("Server error: {}", e);
                    }
                });
            });

            wait_for_server(&url, Duration::from_secs(10));

            open_window(app, &url)?;

            #[cfg(target_os = "macos")]
            {
                let handle = app.handle().clone();
                dock::install(move || {
                    if let Err(e) = open_window(&handle, &url) {
                        tracing::error!("Failed to open window: {e}");
                    }
                });
            }

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

fn main() {
    run();
}
