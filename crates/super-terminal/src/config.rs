use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Application configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_password")]
    pub auth_password: String,
    #[serde(default)]
    pub cert: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub ui_path: Option<String>,
    /// Message bus settings (script sinks).
    #[serde(default)]
    pub bus: BusConfig,
}

/// `bus:` in the config file.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BusConfig {
    /// Commands run for bus changes (see `bus::sinks`).
    #[serde(default)]
    pub sinks: Vec<crate::bus::sinks::SinkConfig>,
}

fn default_port() -> u16 {
    3879
}
fn default_host() -> String {
    "127.0.0.1".to_string()
}
fn default_password() -> String {
    "password".to_string()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            port: default_port(),
            host: default_host(),
            auth_password: default_password(),
            cert: None,
            key: None,
            ui_path: None,
            bus: BusConfig::default(),
        }
    }
}

impl Config {
    /// Load configuration from YAML file + environment variables.
    pub fn load() -> Result<Self> {
        let config_dir = config_dir();
        fs::create_dir_all(&config_dir)?;

        let config_path = config_dir.join("config");
        let mut config = if config_path.exists() {
            let content = fs::read_to_string(&config_path)?;
            serde_yaml::from_str::<Config>(&content).unwrap_or_default()
        } else {
            Config::default()
        };

        // Environment variable overrides
        if let Ok(host) = std::env::var("SUPER_TERMINAL_HOST") {
            config.host = host;
        }
        if let Ok(port) = std::env::var("SUPER_TERMINAL_PORT") {
            if let Ok(p) = port.parse() {
                config.port = p;
            }
        }

        Ok(config)
    }
}

/// Returns ~/.config/super-terminal
pub fn config_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
        .join("super-terminal")
}

/// Returns the database path, respecting SUPER_TERMINAL_DB env var.
pub fn database_path() -> PathBuf {
    if let Ok(path) = std::env::var("SUPER_TERMINAL_DB") {
        PathBuf::from(path)
    } else {
        config_dir().join("database.sqlite")
    }
}

pub fn is_windows() -> bool {
    cfg!(target_os = "windows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_bus_sinks_and_keeps_defaults() {
        let yaml = "bus:\n  sinks:\n    - command: ~/sink.sh\n      when: all\n      timeoutMs: 3000\n    - command: other\n";
        let config: Config = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(config.port, 3879);
        assert_eq!(config.auth_password, "password");
        let sinks = &config.bus.sinks;
        assert_eq!(sinks.len(), 2);
        assert_eq!(sinks[0].when, crate::bus::sinks::When::All);
        assert_eq!(sinks[0].timeout_ms, 3000);
        assert_eq!(sinks[1].when, crate::bus::sinks::When::New);
        assert!(sinks[1].topics.is_empty());
    }
}
