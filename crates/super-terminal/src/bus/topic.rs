//! Topic patterns: topics are `/`-separated (`agent/claude`). In a pattern `*` matches
//! exactly one level and `#` (last) matches any number of levels, including none.
//! An empty pattern matches everything.

pub fn topic_matches(pattern: &str, topic: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() || pattern == "#" {
        return true;
    }
    let mut p = pattern.split('/');
    let mut t = topic.split('/');
    loop {
        match (p.next(), t.next()) {
            (Some("#"), _) => return true,
            (Some("*"), Some(_)) => {}
            (Some(a), Some(b)) if a == b => {}
            (None, None) => return true,
            _ => return false,
        }
    }
}

/// Whether `topic` matches any of `patterns` (comma-separated lists are split too).
pub fn matches_any<S: AsRef<str>>(patterns: &[S], topic: &str) -> bool {
    patterns
        .iter()
        .flat_map(|p| p.as_ref().split(',').map(str::to_string).collect::<Vec<_>>())
        .any(|p| topic_matches(&p, topic))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        assert!(topic_matches("agent/claude", "agent/claude"));
        assert!(!topic_matches("agent/claude", "agent/codex"));
        assert!(topic_matches("agent/*", "agent/codex"));
        assert!(!topic_matches("agent/*", "agent/codex/x"));
        assert!(!topic_matches("agent/*", "agent"));
        assert!(topic_matches("agent/#", "agent"));
        assert!(topic_matches("agent/#", "agent/a/b"));
        assert!(topic_matches("#", "anything/at/all"));
        assert!(topic_matches("", "x"));
        assert!(!topic_matches("ci", "ci/build"));
        assert!(matches_any(&["ci/#", "agent/claude"], "agent/claude"));
        assert!(matches_any(&["ci/#,ui/*"], "ui/focus"));
        assert!(!matches_any::<&str>(&[], "x"));
    }
}
