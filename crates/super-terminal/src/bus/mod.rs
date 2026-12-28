//! Message bus: tools publish small JSON messages to the super-terminal server on their
//! own machine; the server keeps the retained ones as *items* and tells subscribers
//! (WebSocket clients, script sinks, the desktop app's server for remote connections).
//!
//! - An **item** is current state, keyed by `(source, topic, key)`: "Claude session X
//!   needs input". It stays until cleared, until its `pid` exits, until its `ttl` runs
//!   out, or until the terminal it came from exits. Nothing is replayed: a subscriber
//!   that (re)connects takes a snapshot of the current items.
//! - An **event** (`retain: false`) is only passed on to whoever listens right now, e.g.
//!   `ui/focus` asking the UI to focus a terminal.
//! - Items of remote connections are mirrored by `federation` (source `Remote(id)`).
//!
//! Changes go to the WebSocket group `bus` as `bus-change` broadcasts:
//! `{op: "set", item, new, seq}`, `{op: "clear", item, seq}` or `{op: "event", event, seq}`.

pub mod agent;
pub mod cli;
pub mod federation;
pub mod sinks;
pub mod topic;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tracing::{info, warn};

use crate::ws::broadcast::Broadcaster;
use crate::ws::protocol::WsBroadcast;

pub use topic::topic_matches;

/// WebSocket group receiving `bus-change` broadcasts.
pub const GROUP: &str = "bus";
/// Header carrying the bus token on HTTP requests.
pub const TOKEN_HEADER: &str = "x-st-token";

/// Largest `data` accepted per message (serialized).
const MAX_DATA_BYTES: usize = 64 * 1024;
/// Most items kept per source; publishing more fails.
const MAX_ITEMS_PER_SOURCE: usize = 2_000;

/// Where an item lives: published on this server, or mirrored from a remote connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Local,
    Remote(i64),
}

impl Source {
    fn prefix(&self) -> String {
        match self {
            Source::Local => "local".into(),
            Source::Remote(id) => format!("remote-{id}"),
        }
    }
}

/// Who published a message. Stamped by the server that received it (never taken from
/// the publisher), then completed by `federation` for remote items.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Origin {
    /// Host name of the machine the publisher runs on.
    #[serde(default)]
    pub host: String,
    /// Remote connection the item came through (unset on the server it was published on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_name: Option<String>,
    /// Project slug on *this* server (for remote items: the local project showing the
    /// remote project, when there is one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Project slug on the remote server, for remote items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_project: Option<String>,
    /// Terminal id on the server the publisher runs on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// Unique on this server: `<source>|<topic>|<key>`.
    pub id: String,
    pub topic: String,
    pub key: String,
    pub data: Value,
    pub origin: Origin,
    /// Milliseconds since the Unix epoch.
    pub updated_at: u64,
    /// Its remote connection is down: it may be out of date.
    #[serde(default)]
    pub stale: bool,
    #[serde(skip)]
    pid: Option<u32>,
    #[serde(skip)]
    expires_at: Option<Instant>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub topic: String,
    pub data: Value,
    pub origin: Origin,
    pub at: u64,
}

/// A change, as broadcast and as passed to sinks.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Change {
    Set {
        item: Item,
        /// The item's previous value, if it existed (sinks use it to act only on new items).
        #[serde(skip_serializing_if = "Option::is_none")]
        previous: Option<Item>,
    },
    Clear {
        item: Item,
    },
    Event {
        event: Event,
    },
}

/// What a publisher asks for (HTTP `POST /bus/publish`, WS `post:publish`, the CLI).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Publish {
    pub topic: String,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub data: Value,
    /// Keep it as an item. Defaults to true when a `key` is given.
    #[serde(default)]
    pub retain: Option<bool>,
    /// Remove the item `(topic, key)` instead.
    #[serde(default)]
    pub clear: bool,
    /// Seconds until the item expires.
    #[serde(default)]
    pub ttl: Option<u64>,
    /// Remove the item when this process exits.
    #[serde(default)]
    pub pid: Option<u32>,
    /// Terminal the publisher runs in (`$SUPER_TERMINAL_TERMINAL_ID`).
    #[serde(default)]
    pub terminal: Option<i64>,
}

struct Inner {
    items: HashMap<String, Item>,
    seq: u64,
}

pub struct Bus {
    inner: Mutex<Inner>,
    broadcaster: Arc<Broadcaster>,
    sinks: sinks::Sinks,
    token: String,
    host: String,
    /// Last prompt per Claude session, used as the title of its items.
    agent_prompts: Mutex<HashMap<String, String>>,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

impl Bus {
    pub fn new(broadcaster: Arc<Broadcaster>, sink_configs: Vec<sinks::SinkConfig>) -> Arc<Self> {
        let bus = Arc::new(Self {
            inner: Mutex::new(Inner { items: HashMap::new(), seq: 0 }),
            broadcaster,
            sinks: sinks::Sinks::start(sink_configs),
            token: load_or_create_token(),
            host: hostname(),
            agent_prompts: Mutex::new(HashMap::new()),
        });
        // Items whose process exited or whose ttl ran out.
        let weak = Arc::downgrade(&bus);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(3));
            loop {
                tick.tick().await;
                let Some(bus) = weak.upgrade() else { break };
                bus.sweep();
            }
        });
        bus
    }

    /// Token for the bus HTTP endpoints (also given to every terminal as
    /// `$SUPER_TERMINAL_BUS_TOKEN`).
    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn accepts_token(&self, token: &str) -> bool {
        crate::auth::constant_time_eq(token.as_bytes(), self.token.as_bytes())
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    /// A message from a publisher on this server.
    pub fn publish(&self, msg: Publish, origin: Origin) -> anyhow::Result<()> {
        validate_topic(&msg.topic)?;
        let key = msg.key.clone().unwrap_or_default();
        if msg.clear {
            self.clear(Source::Local, &msg.topic, &key);
            return Ok(());
        }
        let size = serde_json::to_string(&msg.data).map(|s| s.len()).unwrap_or(0);
        if size > MAX_DATA_BYTES {
            anyhow::bail!("data is {size} bytes; the limit is {MAX_DATA_BYTES}");
        }
        if msg.retain.unwrap_or(msg.key.is_some()) {
            let ttl = msg.ttl.map(Duration::from_secs);
            self.set(Source::Local, &msg.topic, &key, msg.data, origin, msg.pid, ttl)
        } else {
            self.event(&msg.topic, msg.data, origin);
            Ok(())
        }
    }

    /// Set (or replace) an item.
    #[allow(clippy::too_many_arguments)]
    pub fn set(
        &self,
        source: Source,
        topic: &str,
        key: &str,
        data: Value,
        origin: Origin,
        pid: Option<u32>,
        ttl: Option<Duration>,
    ) -> anyhow::Result<()> {
        let id = item_id(source, topic, key);
        let mut inner = self.inner.lock().unwrap();
        if !inner.items.contains_key(&id) {
            let prefix = format!("{}|", source.prefix());
            let count = inner.items.keys().filter(|k| k.starts_with(&prefix)).count();
            if count >= MAX_ITEMS_PER_SOURCE {
                anyhow::bail!("too many items ({count}); clear some first");
            }
        }
        let item = Item {
            id: id.clone(),
            topic: topic.to_string(),
            key: key.to_string(),
            data,
            origin,
            updated_at: now_ms(),
            stale: false,
            pid,
            expires_at: ttl.map(|t| Instant::now() + t),
        };
        let previous = inner.items.get(&id).cloned();
        if let Some(prev) = &previous {
            if prev.data == item.data && prev.origin == item.origin && !prev.stale {
                // Same content: keep its time, only refresh liveness.
                let entry = inner.items.get_mut(&id).unwrap();
                entry.pid = item.pid.or(entry.pid);
                entry.expires_at = item.expires_at;
                return Ok(());
            }
        }
        inner.items.insert(id, item.clone());
        self.emit(&mut inner, Change::Set { item, previous });
        Ok(())
    }

    pub fn clear(&self, source: Source, topic: &str, key: &str) {
        let id = item_id(source, topic, key);
        let mut inner = self.inner.lock().unwrap();
        if let Some(item) = inner.items.remove(&id) {
            self.emit(&mut inner, Change::Clear { item });
        }
    }

    /// Remove the items matching `pred`.
    pub fn clear_where(&self, pred: impl Fn(&Item) -> bool) {
        let mut inner = self.inner.lock().unwrap();
        let ids: Vec<String> = inner.items.values().filter(|i| pred(i)).map(|i| i.id.clone()).collect();
        for id in ids {
            if let Some(item) = inner.items.remove(&id) {
                self.emit(&mut inner, Change::Clear { item });
            }
        }
    }

    /// Items published from a terminal of this server that has exited.
    pub fn terminal_exited(&self, terminal_id: i64) {
        let prefix = format!("{}|", Source::Local.prefix());
        self.clear_where(|i| i.id.starts_with(&prefix) && i.origin.terminal == Some(terminal_id));
    }

    pub fn event(&self, topic: &str, data: Value, origin: Origin) {
        let mut inner = self.inner.lock().unwrap();
        let event = Event { topic: topic.to_string(), data, origin, at: now_ms() };
        self.emit(&mut inner, Change::Event { event });
    }

    /// Current items, optionally only those whose topic matches `pattern`.
    pub fn items(&self, pattern: Option<&str>) -> Vec<Item> {
        let inner = self.inner.lock().unwrap();
        let mut items: Vec<Item> = inner
            .items
            .values()
            .filter(|i| pattern.map_or(true, |p| topic_matches(p, &i.topic)))
            .cloned()
            .collect();
        items.sort_by(|a, b| a.updated_at.cmp(&b.updated_at).then_with(|| a.id.cmp(&b.id)));
        items
    }

    /// Snapshot for a subscriber: items and the sequence number they correspond to.
    pub fn snapshot(&self, pattern: Option<&str>) -> Value {
        let seq = self.inner.lock().unwrap().seq;
        json!({ "items": self.items(pattern), "seq": seq, "host": self.host })
    }

    // ── Remote connections (see `federation`) ──────────────────────────────

    /// Replace everything mirrored from a connection by a fresh snapshot. Only actual
    /// differences are broadcast, so items that didn't change don't notify again.
    pub fn replace_remote(&self, conn: i64, items: Vec<Item>) {
        let source = Source::Remote(conn);
        let prefix = format!("{}|", source.prefix());
        let mut inner = self.inner.lock().unwrap();
        let mut fresh: HashMap<String, Item> = HashMap::new();
        for item in items.into_iter().take(MAX_ITEMS_PER_SOURCE) {
            let item = remote_item(conn, item);
            fresh.insert(item.id.clone(), item);
        }
        let gone: Vec<String> =
            inner.items.keys().filter(|k| k.starts_with(&prefix) && !fresh.contains_key(*k)).cloned().collect();
        for id in gone {
            if let Some(item) = inner.items.remove(&id) {
                self.emit(&mut inner, Change::Clear { item });
            }
        }
        for (id, item) in fresh {
            let previous = inner.items.get(&id).cloned();
            let same = previous
                .as_ref()
                .is_some_and(|p| p.data == item.data && p.origin == item.origin && !p.stale);
            if same {
                continue;
            }
            inner.items.insert(id, item.clone());
            self.emit(&mut inner, Change::Set { item, previous });
        }
    }

    /// A change broadcast by a remote server.
    pub fn apply_remote(&self, conn: i64, change: &Value) {
        let Some(op) = change.get("op").and_then(Value::as_str) else { return };
        let item = change.get("item").cloned().and_then(|v| serde_json::from_value::<Item>(v).ok());
        match (op, item) {
            ("set", Some(item)) => {
                let item = remote_item(conn, item);
                let mut inner = self.inner.lock().unwrap();
                let previous = inner.items.insert(item.id.clone(), item.clone());
                self.emit(&mut inner, Change::Set { item, previous });
            }
            ("clear", Some(item)) => {
                let id = remote_item(conn, item).id;
                let mut inner = self.inner.lock().unwrap();
                if let Some(item) = inner.items.remove(&id) {
                    self.emit(&mut inner, Change::Clear { item });
                }
            }
            ("event", None) => {
                let Some(event) = change.get("event") else { return };
                let topic = event.get("topic").and_then(Value::as_str).unwrap_or_default();
                if topic.is_empty() {
                    return;
                }
                let data = event.get("data").cloned().unwrap_or(Value::Null);
                let mut origin: Origin =
                    event.get("origin").cloned().and_then(|o| serde_json::from_value(o).ok()).unwrap_or_default();
                origin.connection = Some(conn);
                self.event(topic, data, origin);
            }
            _ => {}
        }
    }

    /// Mark a connection's items as possibly out of date (it is down) or current again.
    pub fn set_remote_stale(&self, conn: i64, stale: bool) {
        let prefix = format!("{}|", Source::Remote(conn).prefix());
        let mut inner = self.inner.lock().unwrap();
        let ids: Vec<String> = inner
            .items
            .values()
            .filter(|i| i.id.starts_with(&prefix) && i.stale != stale)
            .map(|i| i.id.clone())
            .collect();
        for id in ids {
            let Some(entry) = inner.items.get_mut(&id) else { continue };
            let previous = entry.clone();
            entry.stale = stale;
            let item = entry.clone();
            self.emit(&mut inner, Change::Set { item, previous: Some(previous) });
        }
    }

    /// Fill in remote items' local project, connection name, ... (see `federation`).
    pub(crate) fn update_remote_origins(&self, conn: i64, f: impl Fn(&mut Origin)) {
        let prefix = format!("{}|", Source::Remote(conn).prefix());
        let mut inner = self.inner.lock().unwrap();
        let ids: Vec<String> = inner.items.keys().filter(|k| k.starts_with(&prefix)).cloned().collect();
        for id in ids {
            let Some(entry) = inner.items.get_mut(&id) else { continue };
            let previous = entry.clone();
            f(&mut entry.origin);
            if entry.origin != previous.origin {
                let item = entry.clone();
                self.emit(&mut inner, Change::Set { item, previous: Some(previous) });
            }
        }
    }

    pub fn forget_remote(&self, conn: i64) {
        let prefix = format!("{}|", Source::Remote(conn).prefix());
        self.clear_where(|i| i.id.starts_with(&prefix));
    }

    // ── Agent sessions (see `agent`) ───────────────────────────────────────────────

    pub(crate) fn remember_prompt(&self, session: &str, prompt: Option<&str>) {
        let mut prompts = self.agent_prompts.lock().unwrap();
        match prompt {
            Some(p) => {
                prompts.insert(session.to_string(), p.to_string());
            }
            None => {
                prompts.remove(session);
            }
        }
    }

    pub(crate) fn last_prompt(&self, session: &str) -> Option<String> {
        self.agent_prompts.lock().unwrap().get(session).cloned()
    }

    // ── Internals ──────────────────────────────────────────────────────────

    /// Broadcast a change and hand it to the sinks. Called with the lock held, so
    /// subscribers see changes in the order they were made.
    fn emit(&self, inner: &mut Inner, change: Change) {
        inner.seq += 1;
        let mut data = serde_json::to_value(&change).unwrap_or(Value::Null);
        if let Some(obj) = data.as_object_mut() {
            // Subscribers get `new` (the item didn't exist before) instead of the old value.
            if let Change::Set { previous, .. } = &change {
                obj.insert("new".into(), json!(previous.is_none()));
            }
            obj.remove("previous");
            obj.insert("seq".into(), json!(inner.seq));
        }
        let msg = WsBroadcast::new("bus-change", data);
        self.broadcaster.send_to_group(GROUP, &msg.to_json());
        self.sinks.dispatch(&change);
    }

    fn sweep(&self) {
        let now = Instant::now();
        let prefix = format!("{}|", Source::Local.prefix());
        self.clear_where(|i| {
            i.id.starts_with(&prefix)
                && (i.expires_at.is_some_and(|t| t <= now) || i.pid.is_some_and(|p| !process_alive(p)))
        });
    }
}

fn item_id(source: Source, topic: &str, key: &str) -> String {
    format!("{}|{topic}|{key}", source.prefix())
}

/// A remote server's item as mirrored here.
fn remote_item(conn: i64, mut item: Item) -> Item {
    item.id = item_id(Source::Remote(conn), &item.topic, &item.key);
    item.origin.connection = Some(conn);
    item.stale = false;
    // The remote server enforces pid/ttl itself.
    item.pid = None;
    item.expires_at = None;
    item
}

fn validate_topic(topic: &str) -> anyhow::Result<()> {
    if topic.is_empty() || topic.len() > 200 {
        anyhow::bail!("topic must be 1-200 characters");
    }
    if topic.contains(['*', '#', '|']) || topic.chars().any(char::is_whitespace) {
        anyhow::bail!("topic must not contain spaces, '*', '#' or '|'");
    }
    Ok(())
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else { return false };
    if pid <= 0 {
        return false;
    }
    // Signal 0 checks existence; EPERM means it exists but belongs to someone else.
    let ret = unsafe { libc::kill(pid, 0) };
    ret == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
fn process_alive(_pid: u32) -> bool {
    true
}

fn hostname() -> String {
    #[cfg(unix)]
    {
        let mut buf = [0u8; 256];
        let ret = unsafe { libc::gethostname(buf.as_mut_ptr() as *mut libc::c_char, buf.len()) };
        if ret == 0 {
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            let name = String::from_utf8_lossy(&buf[..end]).to_string();
            // Short name, like `hostname -s`.
            if let Some(short) = name.split('.').next().filter(|s| !s.is_empty()) {
                return short.to_string();
            }
        }
    }
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "localhost".into())
}

/// `~/.config/super-terminal/bus-token`
pub fn token_path() -> PathBuf {
    crate::config::config_dir().join("bus-token")
}

/// The bus token, created on first use (readable only by the user). Kept across
/// restarts so local tools (Hammerspoon, scripts) don't need to re-read it.
fn load_or_create_token() -> String {
    let path = token_path();
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let t = existing.trim();
        if t.len() >= 32 && t.chars().all(|c| c.is_ascii_hexdigit()) {
            return t.to_string();
        }
    }
    let token = random_hex(32);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match write_private(&path, &token) {
        Ok(()) => info!(path = %path.display(), "Created bus token"),
        Err(e) => warn!(path = %path.display(), error = %e, "Could not save the bus token"),
    }
    token
}

fn write_private(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(contents.as_bytes())
}

fn random_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    let filled = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut buf))
        .is_ok();
    if !filled {
        // No /dev/urandom (Windows): hash whatever varies.
        use sha2::{Digest, Sha256};
        let seed = format!("{:?}{}{:p}", SystemTime::now(), std::process::id(), &buf);
        let digest = Sha256::digest(seed.as_bytes());
        for (i, b) in buf.iter_mut().enumerate() {
            *b = digest[i % digest.len()];
        }
    }
    buf.iter().map(|b| format!("{b:02x}")).collect()
}

/// Values every terminal of this server gets, so publishers know where to publish.
#[derive(Debug, Clone)]
pub struct PtyEnv {
    pub url: String,
    pub token: String,
}

static PTY_ENV: OnceLock<PtyEnv> = OnceLock::new();

/// Set once when the server starts.
pub fn set_pty_env(env: PtyEnv) {
    let _ = PTY_ENV.set(env);
}

/// Environment variables for a terminal's shell.
pub fn pty_env(terminal_id: i64) -> Vec<(String, String)> {
    let mut vars = vec![("SUPER_TERMINAL_TERMINAL_ID".to_string(), terminal_id.to_string())];
    if let Some(env) = PTY_ENV.get() {
        vars.push(("SUPER_TERMINAL_URL".into(), env.url.clone()));
        vars.push(("SUPER_TERMINAL_BUS_TOKEN".into(), env.token.clone()));
    }
    vars
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bus() -> Arc<Bus> {
        Arc::new(Bus {
            inner: Mutex::new(Inner { items: HashMap::new(), seq: 0 }),
            broadcaster: Broadcaster::new(),
            sinks: sinks::Sinks::disabled(),
            token: "t".repeat(64),
            host: "here".into(),
            agent_prompts: Mutex::new(HashMap::new()),
        })
    }

    fn remote(topic: &str, key: &str, data: Value) -> Item {
        Item {
            id: format!("local|{topic}|{key}"),
            topic: topic.into(),
            key: key.into(),
            data,
            origin: Origin { host: "devpod".into(), ..Default::default() },
            updated_at: 1,
            stale: false,
            pid: None,
            expires_at: None,
        }
    }

    #[test]
    fn publish_sets_clears_and_validates() {
        let b = bus();
        let msg = |key: Option<&str>| Publish {
            topic: "agent/claude".into(),
            key: key.map(String::from),
            data: json!({"state": "needs_input"}),
            ..Default::default()
        };
        b.publish(msg(Some("s1")), Origin::default()).unwrap();
        assert_eq!(b.items(None).len(), 1);
        // No key: an event, not kept.
        b.publish(msg(None), Origin::default()).unwrap();
        assert_eq!(b.items(None).len(), 1);
        b.publish(Publish { clear: true, ..msg(Some("s1")) }, Origin::default()).unwrap();
        assert!(b.items(None).is_empty());
        assert!(b.publish(Publish { topic: "a b".into(), ..Default::default() }, Origin::default()).is_err());
        assert!(b.publish(Publish { topic: "a/#".into(), ..Default::default() }, Origin::default()).is_err());
    }

    #[test]
    fn unchanged_set_is_not_a_change() {
        let b = bus();
        let set = |data: Value| b.set(Source::Local, "t", "k", data, Origin::default(), None, None).unwrap();
        set(json!(1));
        let seq = b.inner.lock().unwrap().seq;
        set(json!(1));
        assert_eq!(b.inner.lock().unwrap().seq, seq);
        set(json!(2));
        assert_eq!(b.inner.lock().unwrap().seq, seq + 1);
    }

    #[test]
    fn terminal_exit_and_patterns() {
        let b = bus();
        let origin = |t| Origin { terminal: Some(t), ..Default::default() };
        b.set(Source::Local, "agent/claude", "a", json!(1), origin(1), None, None).unwrap();
        b.set(Source::Local, "ci/build", "b", json!(1), origin(2), None, None).unwrap();
        assert_eq!(b.items(Some("agent/#")).len(), 1);
        assert_eq!(b.items(Some("#")).len(), 2);
        b.terminal_exited(1);
        assert_eq!(b.items(None).len(), 1);
        assert_eq!(b.items(None)[0].topic, "ci/build");
    }

    #[test]
    fn expired_and_dead_items_are_swept() {
        let b = bus();
        b.set(Source::Local, "t", "ttl", json!(1), Origin::default(), None, Some(Duration::ZERO)).unwrap();
        b.set(Source::Local, "t", "pid", json!(1), Origin::default(), Some(std::process::id()), None).unwrap();
        b.sweep();
        let items = b.items(None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].key, "pid", "this process is alive");
    }

    #[test]
    fn remote_snapshot_replaces_only_differences() {
        let b = bus();
        b.replace_remote(7, vec![remote("agent/claude", "a", json!(1)), remote("agent/claude", "b", json!(1))]);
        assert_eq!(b.items(None).len(), 2);
        assert!(b.items(None).iter().all(|i| i.origin.connection == Some(7) && i.id.starts_with("remote-7|")));

        b.set_remote_stale(7, true);
        assert!(b.items(None).iter().all(|i| i.stale));

        let seq = b.inner.lock().unwrap().seq;
        // "a" unchanged (but stale → refreshed), "b" gone, "c" new.
        b.replace_remote(7, vec![remote("agent/claude", "a", json!(1)), remote("agent/claude", "c", json!(2))]);
        let keys: Vec<String> = b.items(None).into_iter().map(|i| i.key).collect();
        assert_eq!(keys.len(), 2);
        assert!(keys.contains(&"a".into()) && keys.contains(&"c".into()));
        assert!(b.items(None).iter().all(|i| !i.stale));
        assert_eq!(b.inner.lock().unwrap().seq, seq + 3, "clear b, refresh a, set c");

        // Remote changes are applied under the connection's source.
        b.apply_remote(7, &json!({"op": "clear", "item": remote("agent/claude", "a", json!(1))}));
        assert_eq!(b.items(None).len(), 1);
        b.forget_remote(7);
        assert!(b.items(None).is_empty());
    }
}
