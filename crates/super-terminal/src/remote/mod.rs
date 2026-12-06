//! Remote connections: terminals of a project can run on other super-terminal
//! servers, reached over an SSH port forward or directly over HTTP. The UI talks to
//! them through `/remote/:id/ws` on this server (see `proxy`).

pub mod bootstrap;
mod env;
pub mod http;
mod manager;
pub mod proxy;
pub mod spec;
mod ssh;
mod state;
pub mod ssh_config;

pub use manager::{ConnState, ConnectionStatus, RemoteManager, Target};
