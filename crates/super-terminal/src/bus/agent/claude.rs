//! Claude Code dialect: hook JSON → `Report` (see the parent module for the item).
//!
//! | Hook                                         | Event                                  |
//! |----------------------------------------------|----------------------------------------|
//! | PermissionRequest, Notification (permission) | needs, kind `permission`               |
//! | PreToolUse AskUserQuestion / ExitPlanMode    | needs, kind `question` / `plan`        |
//! | Notification (idle, other)                   | needs, kind `idle` / `notice`          |
//! | Stop                                         | needs, kind `done`                     |
//! | StopFailure                                  | needs, kind `error`                    |
//! | UserPromptSubmit, other PreToolUse, PostToolUse(Failure), PermissionDenied, SessionStart | clear |
//! | SessionEnd                                   | end                                    |
//!
//! The hook command (same on every machine; see `hook_command`) posts the raw hook
//! JSON to `/bus/hook/claude` with Claude's pid (`$PPID` of the hook shell), so the
//! item also disappears if Claude exits without a SessionEnd.

use anyhow::{bail, Result};
use serde_json::{json, Value};

use super::{flatten, Event, Report};

/// Parse a Claude Code hook payload.
pub fn parse(payload: &Value) -> Result<Report> {
    let s = |k: &str| payload.get(k).and_then(Value::as_str).unwrap_or_default();
    let session = s("session_id");
    if session.is_empty() {
        bail!("hook payload without session_id");
    }
    Ok(Report {
        agent: "claude".into(),
        session: session.to_string(),
        event: event(payload),
        prompt: prompt(payload),
        cwd: s("cwd").to_string(),
    })
}

fn event(payload: &Value) -> Event {
    let s = |k: &str| payload.get(k).and_then(Value::as_str).unwrap_or_default();
    let tool = s("tool_name");
    let needs = |kind: &str, detail: String| Event::Needs { kind: kind.to_string(), detail, title: None };
    match s("hook_event_name") {
        "PermissionRequest" => needs("permission", format!("permission: {}", tool_summary(tool, payload.get("tool_input")))),
        "Notification" => {
            let message = s("message");
            match s("notification_type") {
                "permission_prompt" => needs("permission", message.to_string()),
                "idle_prompt" => needs("idle", message.to_string()),
                "elicitation_dialog" => needs("question", message.to_string()),
                "auth_success" => Event::Ignore,
                _ if message.to_ascii_lowercase().contains("permission") => needs("permission", message.to_string()),
                _ if message.to_ascii_lowercase().contains("waiting for your input") => needs("idle", message.to_string()),
                _ => needs("notice", message.to_string()),
            }
        }
        "PreToolUse" => match tool {
            "AskUserQuestion" => needs("question", question_text(payload.get("tool_input"))),
            "ExitPlanMode" => needs("plan", "plan ready for review".into()),
            _ => Event::Clear,
        },
        "Stop" => needs("done", "finished".into()),
        "StopFailure" => {
            let error = [s("error"), s("message")].into_iter().find(|e| !e.is_empty()).unwrap_or("stopped with an error");
            needs("error", error.to_string())
        }
        "UserPromptSubmit" | "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" | "SessionStart" => Event::Clear,
        "SessionEnd" => Event::End,
        _ => Event::Ignore,
    }
}

/// The prompt a UserPromptSubmit carries (remembered as the session's task).
/// Messages Claude Code submits itself (background task results and the like) come
/// wrapped in a tag and aren't the user's task: None, so the previous task stays.
/// Slash commands become their name.
fn prompt(payload: &Value) -> Option<String> {
    if payload.get("hook_event_name").and_then(Value::as_str) != Some("UserPromptSubmit") {
        return None;
    }
    let text = payload.get("prompt").and_then(Value::as_str)?.trim();
    let text = match wrapping_tag(text) {
        Some(_) => tag_text(text, "command-name")?,
        None => text,
    };
    flatten(text)
}

/// `tag` when `text` starts with `<tag>` (lowercase letters and dashes) and closes it.
fn wrapping_tag(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('<')?;
    let tag = &rest[..rest.find('>')?];
    let valid = !tag.is_empty() && tag.chars().all(|c| c.is_ascii_lowercase() || c == '-');
    (valid && text.contains(&format!("</{tag}>"))).then_some(tag)
}

/// Text between `<tag>` and `</tag>`.
fn tag_text<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let open = format!("<{tag}>");
    let start = text.find(&open)? + open.len();
    let end = start + text[start..].find(&format!("</{tag}>"))?;
    Some(&text[start..end])
}

fn tool_summary(tool: &str, input: Option<&Value>) -> String {
    let field = |k: &str| input.and_then(|i| i.get(k)).and_then(Value::as_str);
    let arg = field("command")
        .or_else(|| field("file_path"))
        .or_else(|| field("path"))
        .or_else(|| field("url"))
        .or_else(|| field("pattern"))
        .or_else(|| field("description"));
    match (tool.is_empty(), arg) {
        (true, _) => "tool".into(),
        (false, Some(a)) => format!("{tool} {}", a.split_whitespace().collect::<Vec<_>>().join(" ")),
        (false, None) => tool.to_string(),
    }
}

fn question_text(input: Option<&Value>) -> String {
    input
        .and_then(|i| i.get("questions"))
        .and_then(Value::as_array)
        .and_then(|q| q.first())
        .and_then(|q| q.get("question"))
        .and_then(Value::as_str)
        .map(|q| format!("question: {q}"))
        .unwrap_or_else(|| "question".into())
}

/// The hook command for `~/.claude/settings.json`. The same line works everywhere: in
/// a super-terminal terminal it uses the terminal's `$SUPER_TERMINAL_*` variables;
/// elsewhere it tries the local server on the default port with the token file; with
/// no server, curl fails in milliseconds and Claude carries on.
pub fn hook_command() -> String {
    concat!(
        "curl -s -m 1 -o /dev/null -X POST",
        " -H \"X-ST-Token: ${SUPER_TERMINAL_BUS_TOKEN:-$(cat \"$HOME/.config/super-terminal/bus-token\" 2>/dev/null)}\"",
        " -H 'Content-Type: application/json' --data-binary @-",
        " \"${SUPER_TERMINAL_URL:-http://127.0.0.1:3879}/bus/hook/claude?pid=$PPID&terminal=${SUPER_TERMINAL_TERMINAL_ID:-}\"",
        "; true # super-terminal"
    )
    .to_string()
}

/// Hook events the command is installed for.
pub const HOOK_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PermissionDenied",
    "PostToolUse",
    "PostToolUseFailure",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

/// Add the hook command to a Claude settings document (`~/.claude/settings.json`) for
/// every event in `HOOK_EVENTS`, replacing an older super-terminal entry. Other hooks
/// are kept. Returns whether anything changed.
pub fn install_hooks(settings: &mut Value) -> bool {
    let command = hook_command();
    if !settings.is_object() {
        *settings = json!({});
    }
    let hooks = settings.as_object_mut().unwrap().entry("hooks").or_insert_with(|| json!({}));
    if !hooks.is_object() {
        *hooks = json!({});
    }
    let hooks = hooks.as_object_mut().unwrap();
    let mut changed = false;
    for event in HOOK_EVENTS {
        let groups = hooks.entry(event.to_string()).or_insert_with(|| json!([]));
        if !groups.is_array() {
            *groups = json!([]);
        }
        let groups = groups.as_array_mut().unwrap();
        let before = groups.clone();
        remove_ours(groups);
        groups.push(json!({ "hooks": [{ "type": "command", "command": command, "timeout": 5 }] }));
        changed |= *groups != before;
    }
    changed
}

/// Remove super-terminal's hook entries (for uninstalling). Returns whether anything changed.
pub fn uninstall_hooks(settings: &mut Value) -> bool {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else { return false };
    let mut changed = false;
    for groups in hooks.values_mut() {
        if let Some(groups) = groups.as_array_mut() {
            let before = groups.len();
            let snapshot = groups.clone();
            remove_ours(groups);
            changed |= groups.len() != before || *groups != snapshot;
        }
    }
    hooks.retain(|_, v| v.as_array().map_or(true, |a| !a.is_empty()));
    changed
}

/// Drop our commands from hook groups (and groups left empty).
fn remove_ours(groups: &mut Vec<Value>) {
    let ours = |h: &Value| h.get("command").and_then(Value::as_str).is_some_and(|c| c.ends_with("# super-terminal"));
    for group in groups.iter_mut() {
        if let Some(list) = group.get_mut("hooks").and_then(Value::as_array_mut) {
            list.retain(|h| !ours(h));
        }
    }
    groups.retain(|g| g.get("hooks").and_then(Value::as_array).map_or(true, |l| !l.is_empty()));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hook(event: &str, extra: Value) -> Value {
        let mut v = json!({ "hook_event_name": event, "session_id": "s1", "cwd": "/home/me/web-app" });
        for (k, val) in extra.as_object().unwrap() {
            v[k] = val.clone();
        }
        v
    }

    fn event_of(event: &str, extra: Value) -> Event {
        parse(&hook(event, extra)).unwrap().event
    }

    fn kind(e: &Event) -> &str {
        match e {
            Event::Needs { kind, .. } => kind,
            _ => "",
        }
    }

    #[test]
    fn maps_events() {
        let r = parse(&hook("PermissionRequest", json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf build"}}))).unwrap();
        assert_eq!((r.agent.as_str(), r.session.as_str(), r.cwd.as_str()), ("claude", "s1", "/home/me/web-app"));
        assert_eq!(r.event, Event::Needs { kind: "permission".into(), detail: "permission: Bash rm -rf build".into(), title: None });
        assert_eq!(super::super::needs_data(&r, Some("fix the build")).unwrap()["title"], "fix the build");
        assert_eq!(kind(&event_of("Notification", json!({"notification_type": "idle_prompt", "message": "Claude is waiting for your input"}))), "idle");
        assert_eq!(kind(&event_of("Notification", json!({"message": "Claude needs your permission to use Bash"}))), "permission");
        assert_eq!(event_of("Notification", json!({"notification_type": "auth_success"})), Event::Ignore);
        assert_eq!(kind(&event_of("Stop", json!({}))), "done");
        assert_eq!(kind(&event_of("StopFailure", json!({"error": "rate limited"}))), "error");
        assert_eq!(kind(&event_of("PreToolUse", json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": [{"question": "Which flow?"}]}}))), "question");
        assert_eq!(event_of("PreToolUse", json!({"tool_name": "Bash"})), Event::Clear);
        assert_eq!(event_of("UserPromptSubmit", json!({"prompt": "go"})), Event::Clear);
        assert_eq!(event_of("PostToolUse", json!({})), Event::Clear);
        assert_eq!(event_of("SessionEnd", json!({})), Event::End);
        assert_eq!(event_of("SubagentStop", json!({})), Event::Ignore);
        assert!(parse(&json!({"hook_event_name": "Stop"})).is_err(), "no session id");
    }

    #[test]
    fn prompts_are_flattened() {
        let prompt_of = |p: &str| parse(&hook("UserPromptSubmit", json!({ "prompt": p }))).unwrap().prompt;
        assert_eq!(prompt_of("fix\n  the   build").as_deref(), Some("fix the build"));
        assert_eq!(parse(&hook("Stop", json!({"prompt": "x"}))).unwrap().prompt, None);
        assert_eq!(prompt_of("<task-notification> <task-id>b1</task-id> <status>completed</status> </task-notification>"), None);
        assert_eq!(prompt_of("<command-message>review</command-message>\n<command-name>/review</command-name>").as_deref(), Some("/review"));
        assert_eq!(prompt_of("<div> is wrong here").as_deref(), Some("<div> is wrong here"));
    }

    #[test]
    fn installs_and_uninstalls_hooks_keeping_others() {
        let mut settings = json!({
            "model": "opus",
            "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }] }] }
        });
        assert!(install_hooks(&mut settings));
        assert!(!install_hooks(&mut settings), "idempotent");
        let stop = settings["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2);
        assert_eq!(stop[0]["hooks"][0]["command"], "say done");
        assert!(stop[1]["hooks"][0]["command"].as_str().unwrap().ends_with("# super-terminal"));
        assert!(settings["hooks"]["PreToolUse"][0].get("matcher").is_none());
        assert_eq!(settings["model"], "opus");

        assert!(uninstall_hooks(&mut settings));
        assert_eq!(settings["hooks"]["Stop"].as_array().unwrap().len(), 1);
        assert!(settings["hooks"].get("PreToolUse").is_none());
        assert!(!uninstall_hooks(&mut settings));
    }
}
