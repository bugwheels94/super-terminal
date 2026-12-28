//! Minimal HTTP helpers for health checks (no TLS; super-terminal serves plain HTTP).

use anyhow::{anyhow, bail, Result};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// `GET path` with `Connection: close`, returning the status and body.
pub async fn get(
    host: &str,
    port: u16,
    path: &str,
    cookie: Option<&str>,
    timeout: Duration,
) -> Result<HttpResponse> {
    let fut = async {
        let mut stream = TcpStream::connect((host, port)).await?;
        let mut req = format!(
            "GET {path} HTTP/1.1\r\nHost: {}:{port}\r\nConnection: close\r\nAccept: application/json\r\n",
            host_for_url(host)
        );
        if let Some(cookie) = cookie {
            req.push_str(&format!("Cookie: {cookie}\r\n"));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).await?;

        let mut buf = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let n = stream.read(&mut chunk).await?;
            if n == 0 || buf.len() > 256 * 1024 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let text = String::from_utf8_lossy(&buf).to_string();
        let status = text
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| anyhow!("invalid HTTP response"))?;
        let body = text
            .split_once("\r\n\r\n")
            .map(|(_, b)| b.to_string())
            .unwrap_or_default();
        Ok(HttpResponse { status, body })
    };
    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| anyhow!("timed out"))?
}

#[derive(Debug, Clone, Default)]
pub struct Health {
    pub version: Option<String>,
    /// Build hash; `None` for older releases.
    pub build: Option<String>,
    pub port: Option<u16>,
    pub pid: Option<u32>,
}

/// Probe a super-terminal server. Any HTTP answer below 500 counts as up (older
/// releases have no `/health` and answer with the UI); version/port are read when present.
pub async fn health(host: &str, port: u16, cookie: Option<&str>, timeout: Duration) -> Result<Health> {
    health_at(host, port, "", cookie, timeout).await
}

/// `health` for a server under a base path (e.g. behind a reverse proxy at `/st`).
pub async fn health_at(
    host: &str,
    port: u16,
    base_path: &str,
    cookie: Option<&str>,
    timeout: Duration,
) -> Result<Health> {
    let res = get(host, port, &format!("{base_path}/health"), cookie, timeout).await?;
    if res.status >= 500 {
        bail!("server answered {}", res.status);
    }
    let parsed: Option<serde_json::Value> = serde_json::from_str(res.body.trim()).ok();
    Ok(Health {
        version: parsed
            .as_ref()
            .and_then(|v| v.get("version"))
            .and_then(|v| v.as_str())
            .map(String::from),
        port: parsed
            .as_ref()
            .and_then(|v| v.get("port"))
            .and_then(|v| v.as_u64())
            .map(|p| p as u16),
        build: parsed
            .as_ref()
            .and_then(|v| v.get("build"))
            .and_then(|v| v.as_str())
            .map(String::from),
        pid: parsed
            .as_ref()
            .and_then(|v| v.get("pid"))
            .and_then(|v| v.as_u64())
            .map(|p| p as u32),
    })
}

/// Whether the server accepts our credentials: a real WebSocket handshake on `/ws`
/// (a plain GET is rejected for the missing upgrade before the password is checked).
/// 401/403 means rejected; the socket is dropped as soon as the status line arrives.
pub async fn credentials_accepted(
    host: &str,
    port: u16,
    base_path: &str,
    cookie: Option<&str>,
    timeout: Duration,
) -> Result<bool> {
    let fut = async {
        let mut stream = TcpStream::connect((host, port)).await?;
        let mut req = format!(
            "GET {base_path}/ws HTTP/1.1\r\nHost: {}:{port}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
             Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: c3VwZXItdGVybWluYWwtYXV0aA==\r\nSec-WebSocket-Protocol: ws\r\n",
            host_for_url(host)
        );
        if let Some(cookie) = cookie {
            req.push_str(&format!("Cookie: {cookie}\r\n"));
        }
        req.push_str("\r\n");
        stream.write_all(req.as_bytes()).await?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1024];
        while !buf.windows(2).any(|w| w == b"\r\n") && buf.len() < 8192 {
            let n = stream.read(&mut chunk).await?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
        }
        let status = String::from_utf8_lossy(&buf)
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| anyhow!("invalid HTTP response"))?;
        Ok(status != 401 && status != 403)
    };
    tokio::time::timeout(timeout, fut).await.map_err(|_| anyhow!("timed out"))?
}

/// Host + port (+ optional base path) of an HTTP connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpTarget {
    pub host: String,
    pub port: u16,
    /// Base path without trailing slash ("" for root).
    pub base_path: String,
}

/// Parse `http://host:port/path`, `host:port` or `[::1]:port`. Port defaults to 3879.
pub fn parse_http_url(url: &str) -> Result<HttpTarget> {
    let url = url.trim();
    if url.starts_with("https://") {
        bail!("https is not supported; super-terminal servers speak plain http");
    }
    let rest = url.strip_prefix("http://").unwrap_or(url);
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.is_empty() {
        bail!("missing host");
    }
    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        let end = stripped
            .find(']')
            .ok_or_else(|| anyhow!("invalid IPv6 address"))?;
        let host = &stripped[..end];
        let port = stripped[end + 1..].strip_prefix(':');
        (host.to_string(), port)
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), Some(p)),
            None => (authority.to_string(), None),
        }
    };
    if host.is_empty() || host.contains(|c: char| c.is_whitespace() || c == '@') {
        bail!("invalid host");
    }
    let port = match port {
        Some(p) => p.parse::<u16>().map_err(|_| anyhow!("invalid port"))?,
        None => 3879,
    };
    if port == 0 {
        bail!("invalid port");
    }
    Ok(HttpTarget {
        host,
        port,
        base_path: path.trim_end_matches('/').to_string(),
    })
}

/// Bracket IPv6 literals for use in URLs / Host headers.
pub fn host_for_url(host: &str) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]")
    } else {
        host.to_string()
    }
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Decode `%XX` escapes and `+` (form encoding).
pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push(h * 16 + l);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls() {
        assert_eq!(
            parse_http_url("http://10.0.0.5:4000").unwrap(),
            HttpTarget { host: "10.0.0.5".into(), port: 4000, base_path: "".into() }
        );
        assert_eq!(parse_http_url("devbox").unwrap().port, 3879);
        assert_eq!(parse_http_url("http://h:1/st/").unwrap().base_path, "/st");
        assert_eq!(parse_http_url("[::1]:5000").unwrap().host, "::1");
        assert!(parse_http_url("https://x").is_err());
        assert!(parse_http_url("http://:80").is_err());
        assert!(parse_http_url("h:99999").is_err());
    }

    #[test]
    fn percent_roundtrip() {
        let s = "p@ss w%rd;=&";
        assert_eq!(percent_decode(&percent_encode(s)), s);
        assert_eq!(percent_decode("a+b%21"), "a b!");
        assert_eq!(percent_decode("bad%zz%"), "bad%zz%");
    }
}
