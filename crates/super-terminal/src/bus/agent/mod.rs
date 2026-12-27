//! Coding agents (Claude Code, Codex, ...) → bus items. Only sessions that **need you**
//! have an item: topic `agent/<agent>`, key = session id, data
//! `{state: "needs_input", kind, title, detail, cwd, session, agent}`. The item is cleared
//! as soon as the agent works again or the session ends.
//!
//! Every agent reports in its own way (hook events, payload fields); a dialect turns one
//! report into a `Report`. The rest is shared: the title (the session's last prompt,
//! else its folder), size limits, watching the agent's process, setting and clearing
//! the item. Reports are posted to `/bus/hook/<dialect>`:
//!
//! - `claude`: Claude Code hook JSON (see `claude`).
//! - `agent`: the generic format, for agents without a dialect and for your own scripts:
//!
//! ```json
//! {"agent": "codex", "session": "s1", "event": "needs", "kind": "permission",
//!  "detail": "run rm -rf build?", "prompt": "fix the build", "cwd": "/work/app"}
//! ```
//!
//! `event` is `needs`, `clear` (working again) or `end` (session over). `kind` is one of
//! `permission`, `question`, `plan`, `done`, `idle`, `error`, `notice` (default). `prompt`
//! is remembered as the session's task and titles its later items; `title` names only
//! this item. `detail`, `cwd`, `prompt` and `title` are optional.

pub mod claude;

use anyhow::{bail, Result};
use serde_json::{json, Value};

const TITLE_CHARS: usize = 120;
const DETAIL_CHARS: usize = 200;

/// One report from an agent, whatever its dialect.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// Short name: `claude`, `codex`, ... (the item's topic is `agent/<agent>`).
    pub agent: String,
    pub session: String,
    pub event: Event,
    /// The user's prompt, when the report carries one: the session's task.
    pub prompt: Option<String>,
    pub cwd: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The session needs you. `title` overrides the session's task for this item.
    Needs { kind: String, detail: String, title: Option<String> },
    /// The agent works again (or there is nothing to show): remove the item.
    Clear,
    /// The session ended: remove the item and forget the session.
    End,
    Ignore,
}

/// Parse a report posted to `/bus/hook/<dialect>`.
pub fn parse(dialect: &str, payload: &Value) -> Result<Report> {
    match dialect {
        "claude" => claude::parse(payload),
        "agent" => generic(payload),
        _ => bail!("Unknown agent dialect {dialect:?} (known: claude, agent)"),
    }
}

/// Topic of an agent's items.
pub fn topic(agent: &str) -> String {
    format!("agent/{agent}")
}

/// Key under which a session's task is remembered (sessions of different agents may
/// share ids).
pub fn memory_key(report: &Report) -> String {
    format!("{}|{}", report.agent, report.session)
}

/// Item data for a report that needs you; `task` is the session's remembered prompt.
pub fn needs_data(report: &Report, task: Option<&str>) -> Option<Value> {
    let Event::Needs { kind, detail, title } = &report.event else { return None };
    let title = title
        .as_deref()
        .or(task)
        .map(|t| truncate(t, TITLE_CHARS))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| folder_name(&report.cwd, &report.agent));
    Some(json!({
        "state": "needs_input",
        "kind": kind,
        "title": title,
        "detail": truncate(detail, DETAIL_CHARS),
        "cwd": report.cwd,
        "session": report.session,
        "agent": report.agent,
    }))
}

fn generic(payload: &Value) -> Result<Report> {
    let s = |k: &str| payload.get(k).and_then(Value::as_str).unwrap_or_default().trim();
    let agent = s("agent");
    if agent.is_empty() || agent.len() > 32 || !agent.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
        bail!("agent must be 1-32 lowercase letters, digits or dashes");
    }
    let session = s("session");
    if session.is_empty() {
        bail!("session is required");
    }
    let event = match s("event") {
        "needs" => Event::Needs {
            kind: Some(s("kind")).filter(|k| !k.is_empty()).unwrap_or("notice").to_string(),
            detail: s("detail").to_string(),
            title: Some(s("title")).filter(|t| !t.is_empty()).map(String::from),
        },
        "clear" => Event::Clear,
        "end" => Event::End,
        other => bail!("event must be needs, clear or end (got {other:?})"),
    };
    Ok(Report {
        agent: agent.to_string(),
        session: session.to_string(),
        event,
        prompt: flatten(s("prompt")),
        cwd: s("cwd").to_string(),
    })
}

/// Text on one line with single spaces; None if empty.
pub(crate) fn flatten(text: &str) -> Option<String> {
    Some(text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty())
}

fn folder_name(cwd: &str, fallback: &str) -> String {
    std::path::Path::new(cwd)
        .file_name()
        .and_then(|n| n.to_str())
        .map(String::from)
        .unwrap_or_else(|| fallback.to_string())
}

pub(crate) fn truncate(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(event: Value) -> Result<Report> {
        let mut v = json!({ "agent": "codex", "session": "s1", "cwd": "/work/web-app" });
        for (k, val) in event.as_object().unwrap() {
            v[k] = val.clone();
        }
        parse("agent", &v)
    }

    #[test]
    fn parses_the_generic_format() {
        let r = report(json!({"event": "needs", "kind": "permission", "detail": "run tests?", "prompt": "fix\n the build"})).unwrap();
        assert_eq!(r.prompt.as_deref(), Some("fix the build"));
        let data = needs_data(&r, r.prompt.as_deref()).unwrap();
        assert_eq!((data["kind"].as_str(), data["title"].as_str(), data["agent"].as_str()), (Some("permission"), Some("fix the build"), Some("codex")));
        assert_eq!(topic(&r.agent), "agent/codex");

        let r = report(json!({"event": "needs"})).unwrap();
        let data = needs_data(&r, None).unwrap();
        assert_eq!((data["kind"].as_str(), data["title"].as_str()), (Some("notice"), Some("web-app")), "defaults: notice, folder name");
        let r = report(json!({"event": "needs", "title": "deploy?"})).unwrap();
        assert_eq!(needs_data(&r, Some("old task")).unwrap()["title"], "deploy?", "title beats the task");

        assert_eq!(report(json!({"event": "clear"})).unwrap().event, Event::Clear);
        assert_eq!(report(json!({"event": "end"})).unwrap().event, Event::End);
        assert!(needs_data(&report(json!({"event": "clear"})).unwrap(), None).is_none());
    }

    #[test]
    fn rejects_bad_reports() {
        assert!(report(json!({"event": "sleep"})).is_err());
        assert!(report(json!({"event": "needs", "agent": "Bad Name"})).is_err());
        assert!(report(json!({"event": "needs", "session": ""})).is_err());
        assert!(parse("nope", &json!({})).is_err());
    }

    #[test]
    fn sessions_are_remembered_per_agent() {
        let a = report(json!({"event": "clear"})).unwrap();
        let b = Report { agent: "claude".into(), ..a.clone() };
        assert_ne!(memory_key(&a), memory_key(&b));
        assert_eq!(truncate(&"a".repeat(10), 5), "aaaa…");
    }
}
