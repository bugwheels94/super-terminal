//! `/remote/:id/ws`: relays a browser WebSocket to the remote server of a connection
//! (through the SSH forward, or directly for HTTP connections). The relay does not
//! look at messages, so the remote speaks the normal super-terminal protocol.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message as AxMessage, WebSocket, WebSocketUpgrade};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use futures::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as TMessage;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use tracing::{debug, warn};

use super::RemoteManager;

pub async fn handle(mgr: Arc<RemoteManager>, id: i64, ws: WebSocketUpgrade) -> Response {
    let Some(target) = mgr.target(id) else {
        // Not usable yet: make sure it is connecting (unless the user disconnected it or
        // it gave up, then it waits for an explicit Connect). The browser retries.
        return match mgr.auto_connect(id).await {
            Ok(true) => (StatusCode::SERVICE_UNAVAILABLE, "Connection is not ready").into_response(),
            Ok(false) => (StatusCode::CONFLICT, "Disconnected; use Connect to reconnect").into_response(),
            Err(e) => (StatusCode::NOT_FOUND, e.to_string()).into_response(),
        };
    };

    let mut request = match target.ws_url().into_client_request() {
        Ok(r) => r,
        Err(e) => return (StatusCode::BAD_GATEWAY, e.to_string()).into_response(),
    };
    if let Some(cookie) = &target.cookie {
        if let Ok(value) = HeaderValue::from_str(cookie) {
            request.headers_mut().insert(header::COOKIE, value);
        }
    }

    let upstream = match tokio::time::timeout(
        Duration::from_secs(10),
        tokio_tungstenite::connect_async(request),
    )
    .await
    {
        Ok(Ok((stream, _))) => stream,
        Ok(Err(e)) => {
            warn!(connection = id, error = %e, "Remote WebSocket connect failed");
            return (StatusCode::BAD_GATEWAY, format!("Remote server: {e}")).into_response();
        }
        Err(_) => return (StatusCode::GATEWAY_TIMEOUT, "Remote server timed out").into_response(),
    };

    ws.protocols(["ws"]).on_upgrade(move |socket| relay(id, socket, upstream))
}

async fn relay(id: i64, client: WebSocket, upstream: WebSocketStream<MaybeTlsStream<TcpStream>>) {
    let (mut client_tx, mut client_rx) = client.split();
    let (mut upstream_tx, mut upstream_rx) = upstream.split();

    let to_upstream = async {
        while let Some(Ok(msg)) = client_rx.next().await {
            let msg = match msg {
                AxMessage::Text(t) => TMessage::Text(t.as_str().to_string().into()),
                AxMessage::Binary(b) => TMessage::Binary(b),
                AxMessage::Close(_) => break,
                _ => continue,
            };
            if upstream_tx.send(msg).await.is_err() {
                break;
            }
        }
        let _ = upstream_tx.close().await;
    };

    let to_client = async {
        while let Some(Ok(msg)) = upstream_rx.next().await {
            let msg = match msg {
                TMessage::Text(t) => AxMessage::Text(t.as_str().to_string().into()),
                TMessage::Binary(b) => AxMessage::Binary(b),
                TMessage::Close(_) => break,
                _ => continue,
            };
            if client_tx.send(msg).await.is_err() {
                break;
            }
        }
        // Dropping without a close frame makes the browser reconnect.
    };

    tokio::select! {
        _ = to_upstream => {},
        _ = to_client => {},
    }
    debug!(connection = id, "Remote WebSocket relay closed");
}
