//! Host aliases from the user's OpenSSH config (`~/.ssh/config` and its `Include`s),
//! offered as suggestions when adding an SSH connection.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// OpenSSH's own limit for nested `Include`s.
const MAX_INCLUDE_DEPTH: usize = 16;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SshHost {
    pub alias: String,
    pub host_name: Option<String>,
    pub user: Option<String>,
    pub port: Option<u16>,
}

/// Concrete aliases (no wildcards or negations) from `~/.ssh/config`, in file order.
pub fn list_hosts() -> Vec<SshHost> {
    let Some(home) = dirs::home_dir() else {
        return Vec::new();
    };
    let ssh_dir = home.join(".ssh");
    let mut parser = Parser { ssh_dir: ssh_dir.clone(), home, hosts: Vec::new(), index: HashMap::new() };
    parser.parse_file(&ssh_dir.join("config"), &[], 0);
    parser.hosts
}

struct Parser {
    ssh_dir: PathBuf,
    home: PathBuf,
    hosts: Vec<SshHost>,
    index: HashMap<String, usize>,
}

impl Parser {
    fn parse_file(&mut self, path: &Path, block: &[usize], depth: usize) {
        if depth > MAX_INCLUDE_DEPTH {
            return;
        }
        if let Ok(content) = fs::read_to_string(path) {
            self.parse(&content, block, depth);
        }
    }

    /// `block`: hosts the enclosing `Host` line applies to (for `Include` inside a block).
    fn parse(&mut self, content: &str, block: &[usize], depth: usize) {
        let mut current: Vec<usize> = block.to_vec();
        for line in content.lines() {
            let Some((keyword, args)) = split_line(line) else {
                continue;
            };
            match keyword.to_ascii_lowercase().as_str() {
                "host" => {
                    current = args
                        .iter()
                        .filter(|p| is_concrete(p))
                        .map(|alias| self.host_index(alias))
                        .collect();
                }
                // Can't evaluate Match conditions here; its settings apply to no alias.
                "match" => current.clear(),
                "include" => {
                    for pattern in &args {
                        for file in self.expand_include(pattern) {
                            self.parse_file(&file, &current, depth + 1);
                        }
                    }
                }
                // First value wins, as in ssh.
                "hostname" => self.set(&current, |h| &mut h.host_name, args.first().cloned()),
                "user" => self.set(&current, |h| &mut h.user, args.first().cloned()),
                "port" => {
                    let port = args.first().and_then(|p| p.parse::<u16>().ok());
                    for &i in &current {
                        if self.hosts[i].port.is_none() {
                            self.hosts[i].port = port;
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn host_index(&mut self, alias: &str) -> usize {
        if let Some(&i) = self.index.get(alias) {
            return i;
        }
        self.hosts.push(SshHost { alias: alias.to_string(), ..Default::default() });
        self.index.insert(alias.to_string(), self.hosts.len() - 1);
        self.hosts.len() - 1
    }

    fn set(&mut self, hosts: &[usize], field: impl Fn(&mut SshHost) -> &mut Option<String>, value: Option<String>) {
        for &i in hosts {
            let slot = field(&mut self.hosts[i]);
            if slot.is_none() {
                *slot = value.clone();
            }
        }
    }

    /// Files matched by an `Include` argument: `~` expanded, relative to `~/.ssh`,
    /// wildcards in the file name, sorted like ssh does.
    fn expand_include(&self, pattern: &str) -> Vec<PathBuf> {
        let path = if let Some(rest) = pattern.strip_prefix("~/") {
            self.home.join(rest)
        } else if Path::new(pattern).is_absolute() {
            PathBuf::from(pattern)
        } else {
            self.ssh_dir.join(pattern)
        };
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !name.contains(['*', '?']) {
            return vec![path];
        }
        let Some(dir) = path.parent() else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| wildcard_match(&name, &entry.file_name().to_string_lossy()))
            .map(|entry| entry.path())
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        files
    }
}

/// `Keyword args...` or `Keyword=args`; comments and blank lines give `None`.
fn split_line(line: &str) -> Option<(String, Vec<String>)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let end = line.find(|c: char| c.is_whitespace() || c == '=').unwrap_or(line.len());
    let keyword = line[..end].to_string();
    let rest = line[end..].trim_start();
    let rest = rest.strip_prefix('=').unwrap_or(rest);
    Some((keyword, split_args(rest)))
}

/// Whitespace-separated arguments; double quotes group, a `#` starts a comment.
fn split_args(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut has_token = false;
    for c in s.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has_token = true;
            }
            '#' if !quoted => break,
            c if c.is_whitespace() && !quoted => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

/// A Host pattern that names one host (no `*`/`?` wildcards, no `!` negation).
fn is_concrete(pattern: &str) -> bool {
    !pattern.is_empty() && !pattern.contains(['*', '?', '!'])
}

/// `*` and `?` wildcards, as in ssh's file globs.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(content: &str, dir: &Path) -> Vec<SshHost> {
        let mut parser = Parser {
            ssh_dir: dir.to_path_buf(),
            home: dir.to_path_buf(),
            hosts: Vec::new(),
            index: HashMap::new(),
        };
        parser.parse(content, &[], 0);
        parser.hosts
    }

    #[test]
    fn lists_concrete_aliases_with_details() {
        let config = r#"
# comment
Host devbox  devbox-alt
    HostName 10.0.0.5
    User me
    Port 2222
Host *.internal !bastion
    User nobody
Host=gh
  hostname="github.com" # trailing comment
Match host foo
  User ignored
Host devbox
  User second-wins-not
"#;
        let hosts = parse(config, Path::new("/nonexistent"));
        assert_eq!(hosts.iter().map(|h| h.alias.as_str()).collect::<Vec<_>>(), ["devbox", "devbox-alt", "gh"]);
        assert_eq!(hosts[0].host_name.as_deref(), Some("10.0.0.5"));
        assert_eq!(hosts[0].user.as_deref(), Some("me"));
        assert_eq!(hosts[0].port, Some(2222));
        assert_eq!(hosts[2].host_name.as_deref(), Some("github.com"));
        assert_eq!(hosts[2].user, None);
    }

    #[test]
    fn follows_includes_with_wildcards() {
        let dir = std::env::temp_dir().join(format!("st-sshcfg-{}", std::process::id()));
        fs::create_dir_all(dir.join("conf.d")).unwrap();
        fs::write(dir.join("conf.d/b.conf"), "Host beta\n  User b\n").unwrap();
        fs::write(dir.join("conf.d/a.conf"), "Host alpha\n").unwrap();
        fs::write(dir.join("conf.d/skip.txt"), "Host nope\n").unwrap();
        let hosts = parse("Include conf.d/*.conf\nHost gamma\n", &dir);
        fs::remove_dir_all(&dir).ok();
        assert_eq!(hosts.iter().map(|h| h.alias.as_str()).collect::<Vec<_>>(), ["alpha", "beta", "gamma"]);
        assert_eq!(hosts[1].user.as_deref(), Some("b"));
    }

    #[test]
    fn wildcards() {
        assert!(wildcard_match("*.conf", "a.conf"));
        assert!(wildcard_match("h?st*", "host-1"));
        assert!(!wildcard_match("*.conf", "a.txt"));
    }
}
