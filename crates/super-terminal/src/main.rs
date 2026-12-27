use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser, Debug)]
#[command(
    name = "super-terminal",
    about = "Terminal management server",
    // "1.2.3 (<build hash>)": read by the desktop app to detect a different build.
    version = concat!(env!("CARGO_PKG_VERSION"), " (", env!("SUPER_TERMINAL_BUILD_HASH"), ")")
)]
struct Cli {
    /// Port to listen on
    #[arg(short, long)]
    port: Option<u16>,

    /// Host to bind to
    #[arg(long)]
    host: Option<String>,

    /// Authentication password
    #[arg(long)]
    password: Option<String>,

    /// Path to TLS certificate
    #[arg(long)]
    cert: Option<String>,

    /// Path to TLS key
    #[arg(long)]
    key: Option<String>,

    /// Path to UI static files
    #[arg(long)]
    ui: Option<String>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Start the server in the background unless one is running, then print its status
    /// as a `ST_RESULT {...}` line (used by the desktop app over SSH).
    Ensure {
        /// Port to start on (if not running yet)
        #[arg(short, long, default_value_t = 3879)]
        port: u16,
        /// Replace a running server that is a different build than this binary
        /// (or an older release without build information).
        #[arg(long)]
        replace_other_builds: bool,
    },
    /// Stop the background server started by `ensure`.
    Stop,
    /// Publish a message on the bus of the server this terminal belongs to
    /// ($SUPER_TERMINAL_URL, else http://127.0.0.1:3879).
    ///
    /// With --key it is kept as an item until cleared (or until --ttl / --pid / the
    /// terminal ends); without, it is a one-off event.
    Publish {
        /// Topic, e.g. `ci/build`
        topic: String,
        /// Item key (makes it a kept item)
        #[arg(short, long)]
        key: Option<String>,
        /// JSON data, plain text, or `-` to read stdin
        #[arg(short, long)]
        data: Option<String>,
        /// Remove the item `topic` + `key` instead
        #[arg(long)]
        clear: bool,
        /// Send as a one-off event even with --key
        #[arg(long)]
        event: bool,
        /// Remove the item after this many seconds
        #[arg(long)]
        ttl: Option<u64>,
        /// Remove the item when this process exits
        #[arg(long)]
        pid: Option<u32>,
    },
    /// Add super-terminal's Claude Code hook to ~/.claude/settings.json (keeps a backup).
    InstallClaudeHooks {
        /// Remove it instead
        #[arg(long)]
        uninstall: bool,
    },
    /// Print the Claude Code hook command (to add it by hand or sync it to other hosts).
    HookCommand,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "super_terminal=info".into()),
        )
        .init();

    let cli = Cli::parse();

    match cli.command {
        Some(Command::Ensure { port, replace_other_builds }) => {
            std::process::exit(super_terminal::daemon::ensure(port, replace_other_builds).await)
        }
        Some(Command::Stop) => std::process::exit(super_terminal::daemon::stop().await),
        Some(Command::Publish { topic, key, data, clear, event, ttl, pid }) => {
            let args = super_terminal::bus::cli::PublishArgs { topic, key, data, clear, event, ttl, pid };
            std::process::exit(super_terminal::bus::cli::publish(args).await)
        }
        Some(Command::InstallClaudeHooks { uninstall }) => {
            std::process::exit(super_terminal::bus::cli::install_claude_hooks(uninstall))
        }
        Some(Command::HookCommand) => {
            println!("{}", super_terminal::bus::agent::claude::hook_command());
            return Ok(());
        }
        None => {}
    }

    let mut config = super_terminal::Config::load()?;

    if let Some(port) = cli.port {
        config.port = port;
    }
    if let Some(host) = cli.host {
        config.host = host;
    }
    if let Some(password) = cli.password {
        config.auth_password = password;
    }
    if let Some(cert) = cli.cert {
        config.cert = Some(cert);
    }
    if let Some(key) = cli.key {
        config.key = Some(key);
    }
    if let Some(ui) = cli.ui {
        config.ui_path = Some(ui);
    }

    super_terminal::daemon::write_state(config.port);
    let result = super_terminal::start_server(config).await;
    super_terminal::daemon::remove_state();
    result
}
