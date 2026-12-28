//! A connection's settings, validated once when read from the database. Supervisors
//! work from these instead of the raw row, so an SSH connection without a host, an
//! out-of-range port or an unknown type never gets as far as running a command.

use anyhow::{anyhow, bail, Result};

use super::http::{parse_http_url, HttpTarget};
use crate::db::models::RemoteConnection;

/// Port the remote super-terminal server listens on unless configured.
pub const DEFAULT_REMOTE_PORT: u16 = 3879;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionSpec {
    Ssh(SshSpec),
    Http(HttpSpec),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshSpec {
    pub host: SshWord,
    pub user: Option<SshWord>,
    pub ssh_port: Option<u16>,
    pub remote_port: u16,
    /// Preferred local forward port; `None` picks one.
    pub local_port: Option<u16>,
    pub auto_install: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpSpec {
    pub target: HttpTarget,
    /// Token of the server's password (see `auth`), if it has one.
    pub token: Option<String>,
}

/// A value handed to `ssh` (host, user): can't be mistaken for an option and has no
/// whitespace or shell-significant characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshWord(String);

impl SshWord {
    pub fn host(s: &str) -> Result<Self> {
        Self::new(s).ok_or_else(|| anyhow!("Invalid SSH host"))
    }

    /// A user name; `@` is not allowed (it would change the host).
    pub fn user(s: &str) -> Result<Self> {
        Self::new(s).filter(|w| !w.0.contains('@')).ok_or_else(|| anyhow!("Invalid SSH username"))
    }

    fn new(s: &str) -> Option<Self> {
        let valid = !s.is_empty()
            && !s.starts_with('-')
            && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-@:[]%+".contains(c));
        valid.then(|| Self(s.to_string()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A port setting: `None` stays `None`, anything outside 1..=65535 is an error.
pub fn port(value: Option<i64>, what: &str) -> Result<Option<u16>> {
    value
        .map(|p| u16::try_from(p).ok().filter(|p| *p > 0).ok_or_else(|| anyhow!("{what} must be between 1 and 65535")))
        .transpose()
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

impl TryFrom<&RemoteConnection> for ConnectionSpec {
    type Error = anyhow::Error;

    fn try_from(row: &RemoteConnection) -> Result<Self> {
        match row.kind.as_str() {
            "ssh" => Ok(Self::Ssh(SshSpec {
                host: SshWord::host(non_empty(&row.ssh_host).ok_or_else(|| anyhow!("SSH host is not set"))?)?,
                user: non_empty(&row.ssh_user).map(SshWord::user).transpose()?,
                ssh_port: port(row.ssh_port, "SSH port")?,
                remote_port: port(row.remote_port, "Remote port")?.unwrap_or(DEFAULT_REMOTE_PORT),
                local_port: port(row.local_port, "Local port")?,
                auto_install: row.auto_install != 0,
            })),
            "http" => Ok(Self::Http(HttpSpec {
                target: parse_http_url(row.url.as_deref().unwrap_or(""))?,
                token: non_empty(&row.password).map(crate::auth::token_from_stored),
            })),
            other => bail!("Unknown connection type: {other}"),
        }
    }
}

impl ConnectionSpec {
    pub fn is_ssh(&self) -> bool {
        matches!(self, Self::Ssh(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: &str) -> RemoteConnection {
        RemoteConnection {
            id: 1,
            name: "n".into(),
            kind: kind.into(),
            ssh_host: Some(" box ".into()),
            ssh_user: Some("".into()),
            ssh_port: None,
            remote_port: None,
            local_port: Some(4000),
            auto_install: 1,
            url: Some("http://10.0.0.2:4000".into()),
            password: None,
        }
    }

    #[test]
    fn ssh_rows() {
        let ConnectionSpec::Ssh(s) = ConnectionSpec::try_from(&row("ssh")).unwrap() else { panic!() };
        assert_eq!(s.host.as_str(), "box");
        assert_eq!(s.user, None, "empty user is no user");
        assert_eq!((s.remote_port, s.local_port), (DEFAULT_REMOTE_PORT, Some(4000)));

        let mut bad = row("ssh");
        bad.ssh_host = None;
        assert!(ConnectionSpec::try_from(&bad).is_err());
        bad = row("ssh");
        bad.local_port = Some(70000);
        assert!(ConnectionSpec::try_from(&bad).is_err());
        bad = row("ssh");
        bad.ssh_user = Some("a@b".into());
        assert!(ConnectionSpec::try_from(&bad).is_err());
    }

    #[test]
    fn other_rows() {
        assert!(matches!(ConnectionSpec::try_from(&row("http")).unwrap(), ConnectionSpec::Http(_)));
        assert!(ConnectionSpec::try_from(&row("ftp")).is_err(), "unknown types don't run as http");
    }

    #[test]
    fn words() {
        assert!(SshWord::host("-oProxyCommand=x").is_err());
        assert!(SshWord::host("a b").is_err());
        assert!(SshWord::host("user@host.example:22").is_ok());
        assert!(SshWord::user("me").is_ok());
    }

    #[test]
    fn renaming_keeps_spec() {
        let mut renamed = row("ssh");
        renamed.name = "other".into();
        assert_eq!(ConnectionSpec::try_from(&row("ssh")).unwrap(), ConnectionSpec::try_from(&renamed).unwrap());
    }
}
