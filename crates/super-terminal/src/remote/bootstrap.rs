//! The script run on an SSH host to install/start super-terminal, and parsing of its output.

use base64::Engine;

const SCRIPT: &str = include_str!("bootstrap.sh");

/// Remote command for `ssh host <command>`. The script travels base64-encoded and is
/// decoded with a plain pipe, which works whatever the user's login shell is (sh,
/// bash, zsh, fish) and needs no quoting.
/// It runs in a login shell, like an interactive `ssh` session: the server it starts
/// passes its environment to every terminal, and hosts set things up in the login
/// profile (devpods: UBER_LDAP_UID, and SSH_AUTH_SOCK pointing at a link that follows
/// the current SSH session). `ssh host <command>` alone runs a non-login shell.
/// With `reinstall`, the script installs the latest release with the README's install
/// command and restarts the running server on it.
pub fn remote_command(remote_port: u16, auto_install: bool, reinstall: bool) -> String {
    let script = SCRIPT
        .replace("__PORT__", &remote_port.to_string())
        .replace("__VERSION__", env!("CARGO_PKG_VERSION"))
        .replace("__BUILD__", crate::BUILD_HASH)
        .replace("__AUTO_INSTALL__", if auto_install { "1" } else { "0" })
        .replace("__REINSTALL__", if reinstall { "1" } else { "0" });
    let encoded = base64::engine::general_purpose::STANDARD.encode(script);
    format!("exec $SHELL -l -c 'echo {encoded} | base64 -d | sh'")
}

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Stage(String),
    Result { port: u16, version: Option<String>, build: Option<String> },
    Error(String),
}

/// Recognise a status line printed by the script. Tolerates `\r` and leading noise.
pub fn parse_line(line: &str, default_port: u16) -> Option<Line> {
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(i) = line.find("ST_RESULT ") {
        let json: serde_json::Value = serde_json::from_str(line[i + 10..].trim()).ok()?;
        let port = json
            .get("port")
            .and_then(|p| p.as_u64())
            .map(|p| p as u16)
            .unwrap_or(default_port);
        let version = json.get("version").and_then(|v| v.as_str()).map(String::from);
        let build = json.get("build").and_then(|v| v.as_str()).map(String::from);
        return Some(Line::Result { port, version, build });
    }
    if let Some(i) = line.find("ST_ERROR ") {
        return Some(Line::Error(line[i + 9..].trim().to_string()));
    }
    if let Some(i) = line.find("ST_STAGE ") {
        return Some(Line::Stage(line[i + 9..].trim().to_string()));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_lines() {
        assert_eq!(
            parse_line("ST_RESULT {\"status\":\"started\",\"port\":4000,\"version\":\"1.2.3\",\"build\":\"abc\"}\r", 3879),
            Some(Line::Result { port: 4000, version: Some("1.2.3".into()), build: Some("abc".into()) })
        );
        assert_eq!(
            parse_line("ST_RESULT {\"status\":\"legacy\"}", 3879),
            Some(Line::Result { port: 3879, version: None, build: None })
        );
        assert_eq!(parse_line("ST_ERROR boom", 1), Some(Line::Error("boom".into())));
        assert_eq!(parse_line("\u{1b}[0mST_STAGE Installing", 1), Some(Line::Stage("Installing".into())));
        assert_eq!(parse_line("Welcome to Ubuntu", 1), None);
    }

    #[test]
    fn command_decodes_to_script() {
        let cmd = remote_command(4567, false, true);
        let encoded = cmd.strip_prefix("exec $SHELL -l -c 'echo ").unwrap().split(' ').next().unwrap();
        let script = String::from_utf8(
            base64::engine::general_purpose::STANDARD.decode(encoded).unwrap(),
        )
        .unwrap();
        assert!(script.contains("PORT=4567"));
        assert!(script.contains("AUTO_INSTALL=0"));
        assert!(script.contains("REINSTALL=1"));
        assert!(!script.contains("__"));
    }
}
