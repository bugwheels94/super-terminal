use anyhow::Result;
use axum::{
    extract::{
        ws::{Message, WebSocket},
        Path, Query, WebSocketUpgrade,
    },
    handler::Handler,
    http::{header, HeaderMap, StatusCode, Uri},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Json, Router,
};
use serde_json::json;
use rust_embed::Embed;
use std::sync::Arc;
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;
use tracing::{error, info};

#[derive(Embed)]
#[folder = "../../dist/"]
struct UiAssets;

use crate::bus::{self, Bus};
use crate::config::Config;
use crate::db;
use crate::auth;
use crate::pty;
use crate::remote::http::percent_decode;
use crate::remote::{self, RemoteManager};
use crate::ws::broadcast::Broadcaster;
use crate::ws::protocol::{WsMessage, WsResponse};
use crate::ws::routes::{bus as bus_routes, connection, project, shell_script, terminal, AppState};

/// Default password from the config; while it is unchanged, no password is required.
const DEFAULT_PASSWORD: &str = "password";

const LOGIN_HTML: &str = r#"<!doctype html><html><head><meta charset="utf-8"><title>Super Terminal</title>
<meta name="viewport" content="width=device-width,initial-scale=1"></head>
<body style="font-family:system-ui,sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;background:#f4f4f5">
<form method="post" action="password" style="background:#fff;padding:24px;border-radius:12px;box-shadow:0 8px 32px rgba(0,0,0,.12);display:flex;flex-direction:column;gap:12px;min-width:280px">
<strong>Super Terminal</strong>__ERROR__<input type="password" name="password" placeholder="Password" autofocus required style="padding:8px;font-size:14px">
<button type="submit" style="padding:8px;font-size:14px">Unlock</button></form></body></html>"#;

fn login_page(error: Option<&str>) -> Html<String> {
    let error = error
        .map(|e| format!(r#"<span style="color:#c62828;font-size:13px">{e}</span>"#))
        .unwrap_or_default();
    Html(LOGIN_HTML.replace("__ERROR__", &error))
}

/// `name=value` pairs from the request's cookies.
fn cookies(headers: &HeaderMap) -> impl Iterator<Item = (&str, &str)> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
}

struct ServerState {
    app: AppState,
    /// Token of the required password (see `auth::token`), if one is configured.
    token: Option<String>,
}

impl ServerState {
    fn password_set(&self) -> bool {
        self.token.is_some()
    }

    fn accepts_password(&self, password: &str) -> bool {
        self.token
            .as_ref()
            .map_or(true, |t| auth::constant_time_eq(auth::token(password).as_bytes(), t.as_bytes()))
    }

    /// Bus HTTP endpoints: the bus token header is required (also with a password set:
    /// the cookie alone would let any page in the user's browser publish).
    fn bus_guard(&self, headers: &HeaderMap) -> std::result::Result<(), Response> {
        if !origin_allowed(headers, self.password_set()) {
            return Err(StatusCode::FORBIDDEN.into_response());
        }
        let token = headers.get(bus::TOKEN_HEADER).and_then(|v| v.to_str().ok()).unwrap_or_default();
        if !self.app.bus.accepts_token(token.trim()) {
            return Err((StatusCode::UNAUTHORIZED, "Missing or wrong X-ST-Token").into_response());
        }
        Ok(())
    }

    /// The `st_auth` token cookie, or the plain `password` cookie older releases (and
    /// older desktop apps connecting to this server) send.
    fn authorized(&self, headers: &HeaderMap) -> bool {
        let Some(required) = &self.token else {
            return true;
        };
        cookies(headers).any(|(name, value)| match name {
            auth::COOKIE => auth::constant_time_eq(value.as_bytes(), required.as_bytes()),
            auth::LEGACY_COOKIE => self.accepts_password(&percent_decode(value)),
            _ => false,
        })
    }
}

/// `Set-Cookie` headers for a successful login: the token, and removal of an older
/// release's plain-password cookie.
fn login_cookies(token: &str) -> axum::response::AppendHeaders<[(header::HeaderName, String); 2]> {
    axum::response::AppendHeaders([
        (header::SET_COOKIE, format!("{}={token}; Path=/; HttpOnly; SameSite=Lax", auth::COOKIE)),
        (header::SET_COOKIE, format!("{}=; Path=/; Max-Age=0", auth::LEGACY_COOKIE)),
    ])
}

/// Split `host[:port]` (IPv6 in brackets) into a lowercase host without brackets and an
/// optional port. `None` if it doesn't parse.
fn split_host_port(s: &str) -> Option<(String, Option<u16>)> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let (host, port) = if let Some(rest) = s.strip_prefix('[') {
        let end = rest.find(']')?;
        let port = match &rest[end + 1..] {
            "" => None,
            p => Some(p.strip_prefix(':')?.parse::<u16>().ok()?),
        };
        (&rest[..end], port)
    } else {
        match s.rsplit_once(':') {
            Some((h, p)) => (h, Some(p.parse::<u16>().ok()?)),
            None => (s, None),
        }
    };
    if host.is_empty() || host.contains(|c: char| c.is_whitespace() || c == '/' || c == '@') {
        return None;
    }
    Some((host.to_ascii_lowercase(), port))
}

fn is_loopback_host(host: &str) -> bool {
    host == "localhost"
        || host.ends_with(".localhost")
        || host.parse::<std::net::IpAddr>().map(|ip| ip.is_loopback()).unwrap_or(false)
}

/// Hosts a public DNS name can't stand for, so DNS rebinding can't reach us through them:
/// IP literals, localhost, mDNS `.local` names and single-label names.
fn is_rebinding_safe_host(host: &str) -> bool {
    host.parse::<std::net::IpAddr>().is_ok()
        || is_loopback_host(host)
        || host.ends_with(".local")
        || !host.contains('.')
}

/// Guard against other websites driving the terminal from the user's browser.
/// Only browsers send `Origin` on WebSockets; other clients (our own pass-through,
/// scripts) are unaffected. A browser socket must come from this server's own page or a
/// loopback page (e.g. the Vite dev server). Without a password the `Host` must also be
/// one that DNS rebinding can't produce.
fn origin_allowed(headers: &HeaderMap, password_set: bool) -> bool {
    let Some(origin) = headers.get(header::ORIGIN) else {
        return true;
    };
    let Some(origin) = origin.to_str().ok() else {
        return false;
    };
    // `Origin: null` (sandboxed iframes, file://) or anything unparseable is rejected.
    let parsed = origin
        .strip_prefix("http://")
        .map(|rest| (rest, 80u16))
        .or_else(|| origin.strip_prefix("https://").map(|rest| (rest, 443u16)))
        .and_then(|(rest, default_port)| {
            split_host_port(rest).map(|(host, port)| (host, port.unwrap_or(default_port)))
        });
    let Some((origin_host, origin_port)) = parsed else {
        return false;
    };
    let Some((host, host_port)) = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .and_then(split_host_port)
    else {
        return false;
    };
    let same_origin = origin_host == host && origin_port == host_port.unwrap_or(80);
    if !same_origin && !is_loopback_host(&origin_host) {
        return false;
    }
    password_set || is_rebinding_safe_host(&host)
}


/// Address of this server for programs on the same machine (terminals' publishers).
fn loopback_url(config: &Config) -> String {
    let host = match config.host.as_str() {
        "" | "0.0.0.0" | "::" | "[::]" | "localhost" => "127.0.0.1".to_string(),
        h if h.contains(':') && !h.starts_with('[') => format!("[{h}]"),
        h => h.to_string(),
    };
    format!("http://{host}:{}", config.port)
}

/// Run the super-terminal server.
pub async fn run(config: Config) -> Result<()> {
    let pool = db::init().await?;

    // Files dropped on terminals are kept for a day.
    crate::uploads::start_cleanup();

    let pty_map = pty::new_pty_map();
    let broadcaster = Broadcaster::new();
    let remotes = RemoteManager::new(pool.clone(), broadcaster.clone());

    // Message bus: terminals learn where to publish from their environment.
    let bus = Bus::new(broadcaster.clone(), config.bus.sinks.clone());
    bus::set_pty_env(bus::PtyEnv { url: loopback_url(&config), token: bus.token().to_string() });
    bus::federation::start(bus.clone(), remotes.clone(), pool.clone());

    let screens = crate::screen::Screens::new(pool.clone());
    tokio::spawn(pty::cwd::track(pool.clone(), pty_map.clone()));
    let shells = (pool.clone(), pty_map.clone());
    let state = AppState {
        pool,
        pty_map,
        broadcaster,
        remotes: remotes.clone(),
        output: crate::pty::output::OutputLog::new(),
        bus,
        screens: screens.clone(),
    };

    // Determine UI path
    let ui_path = config.ui_path.clone();

    let token = Some(config.auth_password.as_str())
        .filter(|p| !p.is_empty() && *p != DEFAULT_PASSWORD)
        .map(auth::token);
    if token.is_some() {
        info!("Password protection is enabled");
    }
    bus_routes::start_project_items(state.clone());
    let server_state = Arc::new(ServerState { app: state, token });
    let port = config.port;

    let mut app = Router::new()
        .route(
            "/password",
            post({
                let st = server_state.clone();
                move |body: String| async move {
                    let Some(token) = &st.token else {
                        return Redirect::to("./").into_response();
                    };
                    // Form encoding: `+` is a space.
                    let password = body
                        .split('&')
                        .find_map(|pair| pair.strip_prefix("password="))
                        .map(|v| percent_decode(&v.replace('+', " ")))
                        .unwrap_or_default();
                    if !st.accepts_password(&password) {
                        return (StatusCode::UNAUTHORIZED, login_page(Some("Wrong password"))).into_response();
                    }
                    (login_cookies(token), Redirect::to("./")).into_response()
                }
            }),
        )
        .route(
            "/health",
            get(move || async move {
                Json(json!({
                    "name": "super-terminal",
                    "version": env!("CARGO_PKG_VERSION"),
                    "build": crate::BUILD_HASH,
                    "port": port,
                    "pid": std::process::id(),
                }))
            }),
        )
        // Message bus (see `bus`). Every route needs the bus token header; browsers can't
        // send it cross-site without a CORS preflight, which this server never allows.
        .route(
            "/bus/publish",
            post({
                let st = server_state.clone();
                move |headers: HeaderMap, body: String| async move {
                    if let Err(r) = st.bus_guard(&headers) {
                        return r;
                    }
                    let msg: bus::Publish = match serde_json::from_str(&body) {
                        Ok(m) => m,
                        Err(e) => return (StatusCode::BAD_REQUEST, format!("Invalid message: {e}")).into_response(),
                    };
                    match bus_routes::publish(&st.app, msg).await {
                        Ok(()) => Json(json!({ "ok": true })).into_response(),
                        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
                    }
                }
            }),
        )
        .route(
            "/bus/hook/{dialect}",
            post({
                let st = server_state.clone();
                move |Path(dialect): Path<String>, headers: HeaderMap, Query(q): Query<std::collections::HashMap<String, String>>, body: String| async move {
                    if let Err(r) = st.bus_guard(&headers) {
                        return r;
                    }
                    let payload: serde_json::Value = match serde_json::from_str(&body) {
                        Ok(v) => v,
                        Err(e) => return (StatusCode::BAD_REQUEST, format!("Invalid report: {e}")).into_response(),
                    };
                    let pid = q.get("pid").and_then(|p| p.parse::<u32>().ok()).filter(|p| *p > 1);
                    let terminal = q.get("terminal").and_then(|t| t.parse::<i64>().ok());
                    match bus_routes::agent_hook(&st.app, &dialect, &payload, pid, terminal).await {
                        Ok(()) => Json(json!({ "ok": true })).into_response(),
                        Err(e) => (StatusCode::BAD_REQUEST, e.to_string()).into_response(),
                    }
                }
            }),
        )
        .route(
            "/bus/items",
            get({
                let st = server_state.clone();
                move |headers: HeaderMap, Query(q): Query<std::collections::HashMap<String, String>>| async move {
                    if let Err(r) = st.bus_guard(&headers) {
                        return r;
                    }
                    Json(st.app.bus.snapshot(q.get("topic").map(String::as_str))).into_response()
                }
            }),
        )
        .route(
            "/ws",
            get({
                let st = server_state.clone();
                move |headers: HeaderMap, ws: WebSocketUpgrade| async move {
                    if !origin_allowed(&headers, st.password_set()) {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    if !st.authorized(&headers) {
                        return StatusCode::UNAUTHORIZED.into_response();
                    }
                    ws.protocols(["ws"])
                        .on_upgrade(move |socket| handle_socket(socket, st))
                }
            }),
        )
        .route(
            "/remote/{id}/ws",
            get({
                let st = server_state.clone();
                move |Path(id): Path<i64>, headers: HeaderMap, ws: WebSocketUpgrade| async move {
                    if !origin_allowed(&headers, st.password_set()) {
                        return StatusCode::FORBIDDEN.into_response();
                    }
                    if !st.authorized(&headers) {
                        return StatusCode::UNAUTHORIZED.into_response();
                    }
                    remote::proxy::handle(st.app.remotes.clone(), id, ws).await
                }
            }),
        );

    // Serve UI from filesystem (dev mode) or embedded assets
    if let Some(path) = ui_path {
        app = app.fallback_service(
            ServeDir::new(&path).append_index_html_on_directories(true),
        );
    } else {
        let st = server_state.clone();
        let serve = move |uri: Uri, headers: HeaderMap| async move {
            let path = uri.path().trim_start_matches('/');
            let is_page = path.is_empty() || path == "index.html" || !path.contains('.');
            if is_page && !st.authorized(&headers) {
                return login_page(None).into_response();
            }
            // Swap an older release's plain-password cookie for the token.
            if let (true, Some(token)) = (is_page, &st.token) {
                if cookies(&headers).any(|(name, _)| name == auth::LEGACY_COOKIE) {
                    return (login_cookies(token), serve_embedded(uri).await).into_response();
                }
            }
            serve_embedded(uri).await
        };
        app = app.fallback(serve.layer(CompressionLayer::new()));
    }

    let addr = format!("{}:{}", config.host, config.port);
    info!("Running at {}", addr);

    let listener = tokio::net::TcpListener::bind(&addr).await?;
    let result = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await;
    remotes.shutdown();
    // So the next server restores the screens as they are now, and starts the shells in
    // the folders they are in.
    pty::cwd::save(&shells.0, &shells.1, None).await;
    screens.save_all(std::time::Duration::from_secs(2)).await;
    result?;

    Ok(())
}

async fn serve_embedded(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');

    // Try exact file, then fall back to index.html for SPA routing
    let (path, file) = match UiAssets::get(path) {
        Some(file) => (path, Some(file)),
        None => ("index.html", UiAssets::get("index.html")),
    };

    match file {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_text_plain().to_string();
            (
                StatusCode::OK,
                [(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, cache_control(path).to_string())],
                content.data.into_owned(),
            )
                .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Files in `assets/` have a hash of their content in the name, so a name never changes
/// what it stands for. The rest (index.html, which names them) is asked for every time.
fn cache_control(path: &str) -> &'static str {
    if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    }
}

async fn handle_socket(socket: WebSocket, state: Arc<ServerState>) {
    let (client_id, mut rx) = state.app.broadcaster.add_client();
    let (mut sender, mut receiver) = socket.split();

    use futures::SinkExt;
    use futures::StreamExt;

    // Task to forward broadcasts to this client's WebSocket
    let send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if sender.send(Message::Text(msg.into())).await.is_err() {
                break;
            }
        }
    });

    // Task to handle incoming messages from this client
    let app_state = state.app.clone();
    let recv_task = tokio::spawn(async move {
        while let Some(Ok(msg)) = receiver.next().await {
            match msg {
                Message::Text(text) => {
                    handle_message(&app_state, client_id, &text).await;
                }
                Message::Binary(data) => {
                    if let Ok(text) = String::from_utf8(data.to_vec()) {
                        handle_message(&app_state, client_id, &text).await;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
    });

    tokio::select! {
        _ = send_task => {},
        _ = recv_task => {},
    }

    state.app.broadcaster.remove_client(client_id);
}

async fn handle_message(state: &AppState, client_id: u64, text: &str) {
    let msg: WsMessage = match serde_json::from_str(text) {
        Ok(m) => m,
        Err(e) => {
            error!("Failed to parse WS message: {}", e);
            // Still answer if the frame carries an id, so the request doesn't hang.
            let id = serde_json::from_str::<serde_json::Value>(text)
                .ok()
                .and_then(|v| v.get("id").and_then(serde_json::Value::as_u64));
            if let Some(id) = id {
                let reply = WsResponse::err(Some(id), format!("Invalid request: {e}"));
                state.broadcaster.send_to_client(client_id, &reply.to_json());
            }
            return;
        }
    };

    let result = match msg.namespace.as_str() {
        "project" => project::handle(state, client_id, &msg.name, &msg.data, msg.id).await,
        "terminal" => terminal::handle(state, client_id, &msg.name, &msg.data, msg.id).await,
        "shell-script" => {
            shell_script::handle(state, client_id, &msg.name, &msg.data, msg.id).await
        }
        "connection" => connection::handle(state, client_id, &msg.name, &msg.data, msg.id).await,
        "bus" => bus_routes::handle(state, client_id, &msg.name, &msg.data, msg.id).await,
        other => Err(anyhow::anyhow!("Unknown namespace: {other}")),
    };
    // Project list or running state changed: republish the bus's project items now.
    if (msg.namespace == "project" && !msg.name.starts_with("get:")) || (msg.namespace == "terminal" && msg.name == "get:terminals") {
        bus_routes::projects_changed();
    }

    if let Err(e) = result {
        error!(
            namespace = %msg.namespace,
            name = %msg.name,
            error = %e,
            "Route handler error"
        );
        // Answer requests that failed, so the client's promise doesn't hang forever.
        // (The connection namespace answers its own errors.)
        if let Some(id) = msg.id {
            if msg.namespace != "connection" {
                let reply = WsResponse::err(Some(id), e.to_string());
                state.broadcaster.send_to_client(client_id, &reply.to_json());
            }
        }
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("Failed to install CTRL+C signal handler");
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    info!("Shutting down...");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(origin: Option<&str>, host: &str) -> HeaderMap {
        let mut h = HeaderMap::new();
        if let Some(o) = origin {
            h.insert(header::ORIGIN, o.parse().unwrap());
        }
        h.insert(header::HOST, host.parse().unwrap());
        h
    }

    #[tokio::test]
    async fn only_files_that_exist_are_kept_by_browsers() {
        let cached = |path: String| async move {
            let response = serve_embedded(path.parse().unwrap()).await;
            response.headers()[header::CACHE_CONTROL].to_str().unwrap().contains("immutable")
        };
        let script = UiAssets::iter().find(|p| p.starts_with("assets/") && p.ends_with(".js"));
        if let Some(script) = script {
            assert!(cached(format!("/{script}")).await);
            assert!(!cached("/".into()).await);
            // An older build's file: answered with index.html.
            assert!(!cached("/assets/index-gone.js".into()).await);
        }
    }

    #[test]
    fn origin_rules() {
        // Non-browser clients (no Origin) are always allowed.
        assert!(origin_allowed(&headers(None, "devbox.example.com:3879"), false));
        // Own page, by IP or localhost.
        assert!(origin_allowed(&headers(Some("http://127.0.0.1:3879"), "127.0.0.1:3879"), false));
        assert!(origin_allowed(&headers(Some("http://192.168.1.5:3879"), "192.168.1.5:3879"), false));
        assert!(origin_allowed(&headers(Some("http://[::1]:3879"), "[::1]:3879"), false));
        assert!(origin_allowed(&headers(Some("http://mymac.local:3879"), "mymac.local:3879"), false));
        // Vite dev server on another loopback port.
        assert!(origin_allowed(&headers(Some("http://localhost:1420"), "127.0.0.1:3879"), false));
        // Another website: cross-site WebSocket hijacking.
        assert!(!origin_allowed(&headers(Some("https://evil.example"), "127.0.0.1:3879"), false));
        assert!(!origin_allowed(&headers(Some("https://evil.example"), "127.0.0.1:3879"), true));
        assert!(!origin_allowed(&headers(Some("null"), "127.0.0.1:3879"), false));
        // DNS rebinding: same origin, but a public name; fine only with a password.
        assert!(!origin_allowed(&headers(Some("http://rebind.evil.example:3879"), "rebind.evil.example:3879"), false));
        assert!(origin_allowed(&headers(Some("http://term.example.com:3879"), "term.example.com:3879"), true));
        // Port mismatch is a different origin.
        assert!(!origin_allowed(&headers(Some("http://192.168.1.5:8080"), "192.168.1.5:3879"), false));
    }
}
