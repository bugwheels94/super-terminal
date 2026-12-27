pub(crate) mod auth;
pub mod bus;
pub mod cleanup;
pub mod config;
pub mod daemon;
pub mod db;
pub mod history;
pub mod pty;
pub mod remote;
pub mod screen;
pub(crate) mod utf8;
pub mod server;
pub mod uploads;
pub mod ws;

pub use config::Config;

/// Build hash (git commit) this binary was built from; "unknown" without git.
pub const BUILD_HASH: &str = env!("SUPER_TERMINAL_BUILD_HASH");

use anyhow::Result;

/// Start the super-terminal server with the given configuration.
pub async fn start_server(config: Config) -> Result<()> {
    server::run(config).await
}
